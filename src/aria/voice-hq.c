#include <stdio.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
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
    config.model.kokoro.model = "kokoro-multi-lang-v1_0/model.onnx";
    const char *profile = getenv("POMEVEIL_VOICE_PROFILE");
    config.model.kokoro.voices = profile ? profile : "kokoro-multi-lang-v1_0/voices.bin";
    config.model.kokoro.tokens = "kokoro-multi-lang-v1_0/tokens.txt";
    config.model.kokoro.data_dir = "kokoro-multi-lang-v1_0/espeak-ng-data";
    const char *speaker = getenv("POMEVEIL_SPEAKER");
    int sid = profile ? 0 : (speaker ? atoi(speaker) : 3);
    config.model.kokoro.lang = sid >= 20 && sid <= 27 ? "en-gb" : "en-us";
    config.model.kokoro.length_scale = 1.0f;
    const SherpaOnnxOfflineTts *tts = SherpaOnnxCreateOfflineTts(&config);
    if (!tts) return 2;
    if (sid < 0 || sid >= SherpaOnnxOfflineTtsNumSpeakers(tts)) sid = 0;
    int ok = 0;
    while (fgets(text, sizeof(text), stdin)) {
        text[strcspn(text, "\r\n")] = 0;
        if (!*text) continue;
        char *phrase = text;
        size_t len = strlen(phrase);
        char last_char = phrase[len-1];
        int pause = last_char == ',' || last_char == ';' ? 90 :
                    last_char == '?' || last_char == '!' ? 230 : 160;
        const SherpaOnnxGeneratedAudio *audio =
            SherpaOnnxOfflineTtsGenerate(tts, phrase, sid, 1.0f);
        ok = audio && audio->n > 0 && audio->sample_rate == 24000 && !ferror(stdout);
        if (ok && argc == 2) {
            ok = SherpaOnnxWriteWave(audio->samples, audio->n, audio->sample_rate, argv[1]);
        } else if (ok) {
            // Keep 35 ms around quiet consonants, trimming the model's per-phrase padding.
            int first = 0, last = audio->n, guard = 35 * 24;
            while (first < last && fabsf(audio->samples[first]) < 0.001f) first++;
            while (last > first && fabsf(audio->samples[last - 1]) < 0.001f) last--;
            first = first > guard ? first - guard : 0;
            last = last + guard < audio->n ? last + guard : audio->n;
            ok = emit(audio->samples + first, last - first);
        }
        static const float silence[24 * 400] = {0};
        if (ok && pause) ok = emit(silence, 24 * pause);
        if (audio) SherpaOnnxDestroyOfflineTtsGeneratedAudio(audio);
        if (!ok || argc == 2) break;
    }
    SherpaOnnxDestroyOfflineTts(tts);
    return !ok;
}
