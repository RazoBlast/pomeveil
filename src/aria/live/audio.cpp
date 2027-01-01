// Live voice input. Only the current utterance and a short pre-roll are kept,
// in memory. Silero never waits for Parakeet, even when the CPU is busy.
#include <sherpa-onnx/c-api/c-api.h>
#include <algorithm>
#include <array>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstdint>
#include <deque>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace {
constexpr int hz = 16000;
constexpr int frame = 512;
constexpr int limit = hz * 20;
constexpr int pre_roll = frame * 13;
constexpr int partial_gap = frame * 22;
#define ASR "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/"

struct Request {
    int id;
    bool final;
    std::vector<float> samples;
};
std::deque<Request> queue;
std::mutex queue_mutex;
std::condition_variable cv;
bool finish = false;
std::mutex print_mutex;

void emit(char type, int id, std::string value = {}) {
    for (char &c : value) if ((unsigned char)c < 32) c = ' ';
    std::lock_guard<std::mutex> lock(print_mutex);
    printf("%c %d %s\n", type, id, value.c_str());
    fflush(stdout);
}

void submit(int id, bool final, const std::vector<float> &samples) {
    std::lock_guard<std::mutex> lock(queue_mutex);
    // Latest preview wins. Never process a backlog of outdated speech.
    if (!queue.empty() && !queue.back().final) queue.pop_back();
    if (queue.size() == 2) queue.pop_front();
    queue.push_back({id, final, samples});
    cv.notify_one();
}

void decode() {
    SherpaOnnxOfflineRecognizerConfig cfg{};
    cfg.feat_config.sample_rate = hz;
    cfg.feat_config.feature_dim = 80;
    cfg.model_config.transducer.encoder = ASR "encoder.int8.onnx";
    cfg.model_config.transducer.decoder = ASR "decoder.int8.onnx";
    cfg.model_config.transducer.joiner = ASR "joiner.int8.onnx";
    cfg.model_config.tokens = ASR "tokens.txt";
    cfg.model_config.model_type = "nemo_transducer";
    cfg.model_config.num_threads = 3;
    cfg.model_config.provider = "cpu";
    cfg.decoding_method = "greedy_search";
    const auto *model = SherpaOnnxCreateOfflineRecognizer(&cfg);
    if (!model) std::_Exit(2);
    emit('R',0);
    for (;;) {
        std::unique_lock<std::mutex> lock(queue_mutex);
        cv.wait(lock, []{return finish || !queue.empty();});
        if (queue.empty()) break;
        auto request = std::move(queue.front());
        queue.pop_front();
        lock.unlock();
        auto *s = SherpaOnnxCreateOfflineStream(model);
        if (!s) std::_Exit(3);
        SherpaOnnxAcceptWaveformOffline(s, hz, request.samples.data(), request.samples.size());
        SherpaOnnxDecodeOfflineStream(model, s);
        const auto *result = SherpaOnnxGetOfflineStreamResult(s);
        emit(request.final ? 'F' : 'P', request.id, result && result->text ? result->text : "");
        if (result) SherpaOnnxDestroyOfflineRecognizerResult(result);
        SherpaOnnxDestroyOfflineStream(s);
    }
    SherpaOnnxDestroyOfflineRecognizer(model);
}
}

int main() {
    SherpaOnnxVadModelConfig cfg{};
    cfg.sample_rate = hz;
    cfg.num_threads = 1;
    cfg.provider = "cpu";
    cfg.silero_vad.model = "silero_vad.onnx";
    cfg.silero_vad.window_size = frame;
    cfg.silero_vad.threshold = .5f;
    cfg.silero_vad.min_speech_duration = .14f;
    cfg.silero_vad.min_silence_duration = .5f;
    cfg.silero_vad.max_speech_duration = 19.f;
    auto *vad = SherpaOnnxCreateVoiceActivityDetector(&cfg, 22);
    if (!vad) return 1;
    std::thread decoder(decode);
    std::array<int16_t,frame> pcm;
    std::array<float,frame> samples;
    std::vector<float> speech;
    speech.reserve(limit);
    int id = 0, levels = 0, preview = 0;
    bool talking = false;
    emit('M',0);
    while (fread(pcm.data(),sizeof(int16_t),frame,stdin)==frame) {
        int level = 0;
        for (int i=0; i<frame; i++) {
            samples[i] = pcm[i]/32768.f;
            level += std::abs(int(pcm[i]));
        }
        if (++levels % 2 == 0) emit('L',level/frame);
        speech.insert(speech.end(),samples.begin(),samples.end());
        SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad,samples.data(),frame);
        auto detected = SherpaOnnxVoiceActivityDetectorDetected(vad);
        auto ended = !SherpaOnnxVoiceActivityDetectorEmpty(vad);
        if (!talking && (detected || ended)) {
            talking = true;
            preview = int(speech.size()) + 14 * frame;
            emit('S',++id);
        }
        if (talking && (ended || int(speech.size()) >= limit)) {
            emit('E',id);
            submit(id,true,speech);
            speech.clear();
            talking = false;
            SherpaOnnxVoiceActivityDetectorReset(vad);
        } else if (talking && int(speech.size()) >= preview) {
            // Cap preview work on long passages; final decoding always uses all speech.
            if (speech.size() <= 9*hz) submit(id,false,speech);
            preview += partial_gap;
        } else if (!talking && int(speech.size()) > pre_roll) {
            speech.erase(speech.begin(), speech.end()-pre_roll);
        }
    }
    {
        std::lock_guard<std::mutex> lock(queue_mutex);
        finish = true;
        cv.notify_one();
    }
    decoder.join();
    SherpaOnnxDestroyVoiceActivityDetector(vad);
    return 0;
}
