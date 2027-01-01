#include <sherpa-onnx/c-api/c-api.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int endpoint(const char *path, int followup) {
    SherpaOnnxVadModelConfig cfg = {0};
    cfg.sample_rate = 16000;
    cfg.num_threads = 1;
    cfg.provider = "cpu";
    cfg.silero_vad.model = "silero_vad.onnx";
    cfg.silero_vad.window_size = 512;
    cfg.silero_vad.threshold = 0.45f;
    cfg.silero_vad.min_speech_duration = 0.14f;
    cfg.silero_vad.min_silence_duration = 0.55f;
    cfg.silero_vad.max_speech_duration = 20.f;
    const SherpaOnnxVoiceActivityDetector *vad = SherpaOnnxCreateVoiceActivityDetector(&cfg, 22);
    if (!vad)
        return 1;
    FILE *audio = fopen(path, "rb");
    if (!audio)
        return 1;
    int16_t pcm[512];
    float samples[512];
    int result = 2, idle = 0;
    for (int frame = 0; frame < 625; frame++) {
        int n = 0;
        while (n < 512) {
            int got = fread(pcm + n, sizeof(*pcm), 512 - n, audio);
            if (ferror(audio) || idle > 1900)
                return 1;
            if (!got) {
                idle++;
                clearerr(audio);
                usleep(12000);
            }
            n += got;
        }
        for (int i = 0; i < 512; i++)
            samples[i] = pcm[i] / 32768.f;
        SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad, samples, 512);
        if (!SherpaOnnxVoiceActivityDetectorEmpty(vad)) {
            const SherpaOnnxSpeechSegment *segment = SherpaOnnxVoiceActivityDetectorFront(vad);
            if (segment) {
                // Retain a little context on either side, dropping the idle lead-in.
                int start = segment->start > 2400 ? (int)segment->start - 2400 : 0;
                printf("%d %d\n", start, (int)segment->start + segment->n + 2400);
                SherpaOnnxDestroySpeechSegment(segment);
            }
            result = 0;
            break;
        }
        if (frame >= (followup ? 249 : 187) && !SherpaOnnxVoiceActivityDetectorDetected(vad))
            break;
        if (frame == 624)
            result = 0;
    }
    fclose(audio);
    SherpaOnnxDestroyVoiceActivityDetector(vad);
    return result;
}

static int recognize(const char *path) {
    SherpaOnnxOfflineRecognizerConfig cfg = {0};
    cfg.feat_config.sample_rate = 16000;
    cfg.feat_config.feature_dim = 80;
    cfg.model_config.transducer.encoder = "encoder.int8.onnx";
    cfg.model_config.transducer.decoder = "decoder.int8.onnx";
    cfg.model_config.transducer.joiner = "joiner.int8.onnx";
    cfg.model_config.tokens = "tokens.txt";
    cfg.model_config.model_type = "nemo_transducer";
    cfg.model_config.num_threads = 3;
    cfg.model_config.provider = "cpu";
    cfg.decoding_method = "greedy_search";
    const SherpaOnnxOfflineRecognizer *model = SherpaOnnxCreateOfflineRecognizer(&cfg);
    // The recognizer loads while the recorder and Silero are running.
    int first, end;
    if (!model || scanf("%d %d", &first, &end) != 2 || first < 0 || first >= end || end > 320000)
        return 1;
    FILE *raw = fopen(path, "rb");
    if (!raw || fseek(raw, first * sizeof(int16_t), SEEK_SET))
        return 1;
    static int16_t pcm[320000];
    static float samples[320000];
    int n = fread(pcm, sizeof(*pcm), end - first, raw);
    fclose(raw);
    if (n <= 0)
        return 1;
    for (int i = 0; i < n; i++)
        samples[i] = pcm[i] / 32768.f;
    const SherpaOnnxOfflineStream *stream = SherpaOnnxCreateOfflineStream(model);
    if (!stream)
        return 1;
    SherpaOnnxAcceptWaveformOffline(stream, 16000, samples, n);
    SherpaOnnxDecodeOfflineStream(model, stream);
    const SherpaOnnxOfflineRecognizerResult *result = SherpaOnnxGetOfflineStreamResult(stream);
    if (!result || !result->text)
        return 1;
    puts(result->text);
    fflush(stdout);
    SherpaOnnxDestroyOfflineRecognizerResult(result);
    SherpaOnnxDestroyOfflineStream(stream);
    SherpaOnnxDestroyOfflineRecognizer(model);
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 3)
        return 1;
    if (!strcmp(argv[1], "decode"))
        return recognize(argv[2]);
    return endpoint(argv[2], !strcmp(argv[1], "followup"));
}
