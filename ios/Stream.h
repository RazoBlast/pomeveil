// Accept only a full Pomeveil invitation from this build's certified LAN
// address.
static int invitation(const char *s, unsigned *port) {
  if (!s)
    return 0;
  const char *prefix = "https://" PHONE_HOST ":";
  while (*prefix)
    if (*s++ != *prefix++)
      return 0;
  unsigned p = 0;
  while (*s >= '0' && *s <= '9') {
    p = p * 10 + (*s++ - '0');
    if (p > 65535)
      return 0;
  }
  if (p < 1024 || *s++ != '/' || *s++ != '#')
    return 0;
  for (int n = 0; n < 48; n++, s++)
    if (!((*s >= '0' && *s <= '9') || (*s >= 'a' && *s <= 'f')))
      return 0;
  *port = p;
  return !*s;
}

typedef struct {
  double phase, sum;
  unsigned count, used;
  short samples[640];
} Frame;
static int sample(Frame *f, float value, double rate) {
  f->sum += value;
  f->count++;
  f->phase += 16000;
  if (f->phase < rate)
    return 0;
  f->phase -= rate;
  double mean = f->sum / f->count;
  f->sum = f->count = 0;
  f->samples[f->used++] = (short)(32767 * (mean > 1    ? 1
                                           : mean < -1 ? -1
                                                       : mean));
  if (f->used != 640)
    return 0;
  f->used = 0;
  return 1;
}
