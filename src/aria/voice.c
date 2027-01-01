#include <stdio.h>
#include <sherpa-onnx/c-api/c-api.h>

static int32_t emit(const float *samples, int32_t count) {
    return fwrite(samples, sizeof(float), count, stdout) == (size_t)count && fflush(stdout) == 0;
}

int main(int argc, char **argv) {
    char text[4096] = {0};
    if (argc > 2) return 1;
    SherpaOnnxOfflineTtsConfig config = {0};
    config.model.num_threads = 3;
    config.model.provider = "cpu";
    config.max_num_sentences = 1;
    config.silence_scale = 0.85f;
    config.model.kokoro.model = "kokoro-en-v0_19/model.onnx";
    config.model.kokoro.voices = "kokoro-en-v0_19/voices.bin";
    config.model.kokoro.tokens = "kokoro-en-v0_19/tokens.txt";
    config.model.kokoro.data_dir = "kokoro-en-v0_19/espeak-ng-data";
    config.model.kokoro.length_scale = 1.0f;
    const SherpaOnnxOfflineTts *tts = SherpaOnnxCreateOfflineTts(&config);
    if (!tts) return 2;
    int ok = 0;
    while (fgets(text, sizeof(text), stdin)) {
        const SherpaOnnxGeneratedAudio *audio = argc == 2
            ? SherpaOnnxOfflineTtsGenerate(tts, text, 0, 1.0f)
            : SherpaOnnxOfflineTtsGenerateWithCallback(tts, text, 0, 1.0f, emit);
        ok = audio && audio->n > 0 && audio->sample_rate == 24000 && !ferror(stdout);
        if (ok && argc == 2)
            ok = SherpaOnnxWriteWave(audio->samples, audio->n, audio->sample_rate, argv[1]);
        if (audio) SherpaOnnxDestroyOfflineTtsGeneratedAudio(audio);
        if (!ok || argc == 2) break;
    }
    SherpaOnnxDestroyOfflineTts(tts);
    return !ok;
}
