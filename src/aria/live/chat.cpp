// Private, per-session llama.cpp worker. Frames are length-prefixed on inherited
// pipes. A zero-length input interrupts the current generation. No server, no log.
#include "llama.h"
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <poll.h>
#include <string>
#include <vector>
#include <unistd.h>

static bool interrupted() {
    pollfd p{STDIN_FILENO, POLLIN, 0};
    return poll(&p, 1, 0) > 0;
}

static void packet(const char *data = nullptr, uint32_t len = 0) {
    if (fwrite(&len, 4, 1, stdout) != 1 ||
        (len && fwrite(data, 1, len, stdout) != len) || fflush(stdout)) std::exit(1);
}

int main(int argc, char **argv) {
    if (argc != 3) return 1;
    setvbuf(stdin, nullptr, _IONBF, 0);
    int layers = std::atoi(argv[2]);
    ggml_backend_load_all_from_path(layers > 0 ? "./qwen35" : "./qwen35/cpu");
    if (layers && !ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_GPU)) return 2;
    llama_backend_init();
    auto model_opts = llama_model_default_params();
    model_opts.n_gpu_layers = layers;
    auto model = llama_model_load_from_file(argv[1], model_opts);
    if (!model) return 3;
    auto opts = llama_context_default_params();
    opts.n_ctx = 3072;
    opts.n_batch = opts.n_ubatch = 128;
    opts.n_threads = opts.n_threads_batch = 4;
    auto ctx = llama_init_from_model(model, opts);
    if (!ctx) return 4;
    auto batch = llama_batch_ext_init(ctx);
    auto memory = llama_get_memory(ctx);
    auto vocab = llama_model_get_vocab(model);
    if (!vocab || !batch || !memory) return 5;
    std::vector<llama_token> cache;
    packet(); // ready
    uint32_t length;
    while (fread(&length, sizeof(length), 1, stdin) == 1) {
        if (!length) continue;
        if (length > 32768) return 6;
        std::string prompt(length, '\0');
        if (fread(prompt.data(), 1, length, stdin) != length) return 6;
        std::vector<llama_token> tokens(opts.n_ctx);
        int n = llama_tokenize(vocab, prompt.data(), length, tokens.data(), tokens.size(), true, true);
        if (n < 1 || n + 112 > int(opts.n_ctx)) {packet(); continue;}
        tokens.resize(n);
        // Reuse only an exact prompt prefix. Recurrent models may require a reset.
        size_t same = 0;
        while (same + 1 < tokens.size() && same < cache.size() && tokens[same] == cache[same]) same++;
        if (!same || (same < cache.size() && !llama_memory_seq_rm(memory, 0, same, -1))) {
            llama_memory_clear(memory, true);
            same = 0;
        }
        cache.resize(same);
        auto sampler = llama_sampler_chain_init(llama_sampler_chain_default_params());
        llama_sampler_chain_add(sampler, llama_sampler_init_penalties(llama_vocab_n_tokens(vocab),64,1.08f,0,0));
        llama_sampler_chain_add(sampler, llama_sampler_init_top_k(20));
        llama_sampler_chain_add(sampler, llama_sampler_init_top_p(0.85, 1));
        llama_sampler_chain_add(sampler, llama_sampler_init_temp(.48f));
        llama_sampler_chain_add(sampler, llama_sampler_init_dist(42));
        while (tokens.size() < size_t(n + 106) && !interrupted()) {
            llama_batch_ext_clear(batch);
            auto end = std::min(tokens.size(), cache.size() + opts.n_batch);
            for (size_t i = cache.size(); i < end; ++i) {
                int idx = llama_batch_ext_add_token(batch,0,tokens[i]);
                llama_pos pos = i;
                if (idx < 0 || !llama_batch_ext_set_pos(batch,idx,&pos) ||
                    !llama_batch_ext_set_output_logits(batch,idx,i+1==tokens.size())) return 7;
            }
            if (llama_process(ctx, LLAMA_PROCESS_TYPE_DECODE, batch) != 0) return 8;
            cache.insert(cache.end(),tokens.begin()+cache.size(),tokens.begin()+end);
            if (end < tokens.size() || interrupted()) continue;
            auto id = llama_sampler_sample(sampler,ctx,-1);
            if (llama_vocab_is_eog(vocab,id)) break;
            char piece[2048];
            int size = llama_token_to_piece(vocab,id,piece,sizeof(piece),0,false);
            if (size <= 0) break;
            packet(piece,size);
            tokens.push_back(id);
        }
        llama_sampler_free(sampler);
        packet();
    }
    llama_batch_ext_free(batch);
    llama_free(ctx);
    llama_model_free(model);
    llama_backend_free();
}
