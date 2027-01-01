#include <sherpa-onnx/c-api/c-api.h>
#include <stdio.h>
#include <string.h>

#define MODEL "sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01/"
#define SUFFIX "-epoch-12-avg-2-chunk-16-left-64.int8.onnx"

int main(void) {
    // Alternative Zipformer token paths for AR-ee-uh, AH-ee-ruh,
    // AIR-uh, AY-ruh and EYE-ruh. Every path requires "hey".
    const char *words =
        "▁HE Y ▁A RI A #0.12\n"
        "▁HE Y ▁A R IA #0.12\n"
        "▁HE Y ▁A R Y A #0.12\n"
        "▁HE Y ▁ARE A\n"
        "▁HE Y ▁A I RA #0.19\n"
        "▁HE Y ▁I RA\n"
        "▁HE Y ▁A IR A #0.19\n"
        "▁HE Y ▁E RA #0.34\n"
        "▁HE Y ▁A Y RA\n"
        "▁HE Y ▁A RA #0.55\n"
        "▁HE Y ▁I ▁RU H\n"
        "▁HE Y ▁A ▁RU H\n"
        "▁HE Y ▁A H ▁E ▁RU H\n"
        "▁HE Y ▁ARE ▁E ▁ U H\n"
        "▁HE Y ▁A E RA\n"
        "▁HE Y ▁OR I A\n"
        "▁HE Y ▁A R I A\n"
        "▁HE Y ▁I R A\n"
        "▁HE Y ▁ARE ▁E A\n";
    SherpaOnnxKeywordSpotterConfig cfg = {0};
    cfg.feat_config.sample_rate = 16000;
    cfg.feat_config.feature_dim = 80;
    cfg.model_config.transducer.encoder = MODEL "encoder" SUFFIX;
    cfg.model_config.transducer.decoder = MODEL "decoder" SUFFIX;
    cfg.model_config.transducer.joiner = MODEL "joiner" SUFFIX;
    cfg.model_config.tokens = MODEL "tokens.txt";
    cfg.model_config.provider = "cpu";
    cfg.model_config.num_threads = 1;
    cfg.max_active_paths = 16;
    cfg.num_trailing_blanks = 2;
    cfg.keywords_score = 2.4f;
    cfg.keywords_threshold = 0.24f;
    cfg.keywords_buf = words;
    cfg.keywords_buf_size = strlen(words);
    const SherpaOnnxKeywordSpotter *spotter = SherpaOnnxCreateKeywordSpotter(&cfg);
    if (!spotter)
        return 1;
    const SherpaOnnxOnlineStream *stream = SherpaOnnxCreateKeywordStream(spotter);
    if (!stream)
        return 1;
    int16_t pcm[640];
    float samples[640];
    int hit = 0;
    while (!hit && fread(pcm, sizeof(*pcm), 640, stdin) == 640) {
        for (int i = 0; i < 640; i++)
            samples[i] = pcm[i] / 32768.f;
        SherpaOnnxOnlineStreamAcceptWaveform(stream, 16000, samples, 640);
        while (SherpaOnnxIsKeywordStreamReady(spotter, stream)) {
            SherpaOnnxDecodeKeywordStream(spotter, stream);
            const SherpaOnnxKeywordResult *r = SherpaOnnxGetKeywordResult(spotter, stream);
            hit = r && r->keyword && *r->keyword;
            if (r)
                SherpaOnnxDestroyKeywordResult(r);
            if (hit)
                break;
        }
    }
    SherpaOnnxDestroyOnlineStream(stream);
    SherpaOnnxDestroyKeywordSpotter(spotter);
    return hit ? 0 : 2;
}
