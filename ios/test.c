#include <assert.h>
#include <stdio.h>
#define PHONE_HOST "192.168.0.104"
#include "Stream.h"
#define TOKEN "abcdef0123456789abcdef0123456789abcdef0123456789"
#define PREFIX "https://" PHONE_HOST ":"
int main(void) {
  unsigned port = 0;
  assert(invitation(PREFIX "65535/#" TOKEN, &port) && port == 65535);
  assert(!invitation(PREFIX "65536/#" TOKEN, &port));
  assert(!invitation(PREFIX "443/#" TOKEN, &port));
  assert(!invitation(PREFIX "8800/#" TOKEN "a", &port));
  assert(!invitation(PREFIX "8800/#abc", &port));
  assert(!invitation("https://192.168.0.105:8800/#" TOKEN, &port));
  assert(!invitation("http://192.168.0.104:8800/#" TOKEN, &port));
  assert(!invitation(PREFIX "8800@attacker.invalid/#" TOKEN, &port));
  for (int i = 0; i < 3; i++) {
    int rate = (int[]){16000, 44100, 48000}[i];
    Frame f = {0};
    int packets = 0;
    for (int n = 0; n < rate; n++) {
      if (sample(&f, 0.5f, rate)) {
        packets++;
        for (int j = 0; j < 640; j++)
          assert(f.samples[j] == 16383);
      }
    }
    assert(packets == 25 && f.used == 0 && sizeof(f.samples) == 1280);
  }
  puts("QR and audio framing tests passed");
}
