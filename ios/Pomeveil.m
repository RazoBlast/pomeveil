#import "Interfaces.h"
#import "Stream.h"

static UIColor *rgb(int n) {
  return [UIColor colorWithRed:(n >> 16) / 255.
                         green:((n >> 8) & 255) / 255.
                          blue:(n & 255) / 255.
                         alpha:1];
}
static CGRect box(double x, double y, double w, double h) {
  return (CGRect){{x, y}, {w, h}};
}
static UILabel *text(UIView *parent, NSString *caption, double size,
                     double weight, int color) {
  UILabel *v = [UILabel new];
  [v setText:caption];
  [v setTextAlignment:1];
  [v setNumberOfLines:0];
  [v setFont:[UIFont systemFontOfSize:size weight:weight]];
  [v setTextColor:rgb(color)];
  [parent addSubview:v];
  return v;
}
static void emit(WKWebView *web, NSString *event, id value) {
  NSData *payload =
      [NSJSONSerialization dataWithJSONObject:@[ event, value ?: @"" ]
                                      options:0
                                        error:NULL];
  if (!payload)
    return;
  NSString *json = [[NSString alloc] initWithData:payload encoding:4];
  [web evaluateJavaScript:[NSString stringWithFormat:@"receive(%@)", json]
        completionHandler:nil];
}
static NSString *fingerprint(NSData *cert) {
  unsigned char digest[32];
  CC_SHA256([cert bytes], (unsigned int)[cert length], digest);
  char hex[66];
  unsigned k = 0;
  for (unsigned i = 0; i < 32; i++) {
    if (i == 16)
      hex[k++] = '\n';
    hex[k++] = "0123456789abcdef"[digest[i] >> 4];
    hex[k++] = "0123456789abcdef"[digest[i] & 15];
  }
  hex[k] = 0;
  return [NSString stringWithFormat:@"%s", hex];
}
typedef enum { Idle, Scanning, Pairing, Ready, Recording } Phase;
typedef void (^Reply)(long, NSDictionary *);

@interface PVPeer : UIViewController <AVCaptureMetadataOutputObjectsDelegate,
                                      NSURLSessionTaskDelegate> {
  UILabel *brand, *titleText, *hero, *status, *subtitle;
  UIView *panel, *meter;
  UIButton *primary, *leave;
  AVCaptureSession *camera;
  AVCaptureVideoPreviewLayer *preview;
  NSURLSession *session;
  AVAudioEngine *engine;
  NSString *origin, *key;
  Phase phase;
  unsigned epoch, seq;
  BOOL sending, confirmed;
  double lastAudio;
  NSData *pending, *pinned;
  BOOL refreshing;
@public
  BOOL sharing;
  WKWebView *web;
  NSDictionary *items;
  double deadline;
}
- (void)pause;
- (void)background;
- (void)tap;
- (void)reset;
- (void)refresh;
- (void)sendText:(NSString *)text path:(NSString *)path;
- (NSMutableURLRequest *)fileRequest:(NSString *)path;
- (NSURLSession *)transport;

@end

@implementation PVPeer
- (void)viewDidLoad {
  [super viewDidLoad];
  UIView *v = [self view];
  [v setBackgroundColor:rgb(0x130e20)];
  brand = text(v, @"P O M E V E I L", 13, .5, 0xdaacf4);
  titleText = text(v, sharing ? @"Connect iPhone" : @"Aria Microphone", 27, .48,
                   0xffffff);
  panel = [UIView new];
  [panel setBackgroundColor:rgb(0x30203f)];
  [[panel layer] setCornerRadius:32];
  [panel setClipsToBounds:YES];
  [v addSubview:panel];
  hero = text(panel, @"", 40, .45, 0xf6d1ff);
  meter = [UIView new];
  [meter setBackgroundColor:rgb(0xe998ff)];
  [[meter layer] setCornerRadius:4];
  [panel addSubview:meter];
  status = text(v, @"", 19, .35, 0xffffff);
  subtitle = text(v, @"", 16, 0, 0xd2c1dd);
  primary = [UIButton buttonWithType:0];
  leave = [UIButton buttonWithType:0];
  [primary setTitleColor:rgb(0x291436) forState:0];
  [[primary titleLabel] setFont:[UIFont systemFontOfSize:18 weight:.4]];
  [[primary layer] setCornerRadius:27];
  [primary addTarget:self action:@selector(tap) forControlEvents:64];
  [leave addTarget:self action:@selector(cancel) forControlEvents:64];
  [leave setTitle:@"Disconnect" forState:0];
  [leave setTitleColor:rgb(0xe6bdf9) forState:0];
  [v addSubview:primary];
  [v addSubview:leave];
  [self reset];
  [v setBackgroundColor:[UIColor systemBackgroundColor]];
  [brand setTextColor:[UIColor secondaryLabelColor]];
  [titleText setTextColor:[UIColor labelColor]];
  [status setTextColor:[UIColor labelColor]];
  [subtitle setTextColor:[UIColor secondaryLabelColor]];
  [leave setHidden:NO];
  [leave setTitle:@"Cancel" forState:0];
}
- (void)viewDidLayoutSubviews {
  [super viewDidLayoutSubviews];
  UIEdgeInsets safe = [[self view] safeAreaInsets];
  CGSize size = [[self view] bounds].size;
  double h = size.height - safe.top - safe.bottom, w = size.width, x = 25,
         y = safe.top;
  double side = h - 360;
  if (side > w - 2 * x)
    side = w - 2 * x;
  if (side > 305)
    side = 305;
  if (side < 100)
    side = 100;
  [brand setFrame:box(0, y + 12, w, 20)];
  [titleText setFrame:box(0, y + 38, w, 44)];
  [panel setFrame:box((w - side) / 2, y + 100, side, side)];
  [preview setFrame:[panel bounds]];
  [hero setFrame:[panel bounds]];
  [status setFrame:box(10, y + side + 110, w - 20, 48)];
  [subtitle setFrame:box(x, y + side + 158, w - 2 * x, h - side - 275)];
  [primary setFrame:box(x, y + h - 112, w - 2 * x, 54)];
  [leave setFrame:box(x, y + h - 54, w - 2 * x, 48)];
}
- (void)show:(Phase)p
       title:(NSString *)s
      detail:(NSString *)d
      symbol:(NSString *)icon
      button:(NSString *)button {
  phase = p;
  [status setText:s];
  [subtitle setText:d];
  [hero setText:icon];
  [primary setTitle:button forState:0];
  [primary setBackgroundColor:rgb(p == Recording ? 0xffb7cc : 0xe6b4ff)];
  [leave setHidden:p != Idle];
  [meter setHidden:p != Recording];
  if (!sharing)
    [[UIApplication sharedApplication] setIdleTimerDisabled:p == Recording];
}
- (void)closeCamera {
  [camera stopRunning];
  camera = nil;
  [preview removeFromSuperlayer];
  preview = nil;
}
- (void)reset {
  ++epoch;
  [NSObject cancelPreviousPerformRequestsWithTarget:self];
  [self closeCamera];
  [self silence];
  [session invalidateAndCancel];
  session = nil;
  if (sharing)
    emit(web, @"offline", @"");
  else {
    emit(web, @"voice", @"off");
    emit(web, @"mic", @"off");
  }
  refreshing = NO;
  items = nil;
  pinned = nil;
  key = nil;
  origin = nil;
  seq = 0;
  [self show:Idle
       title:sharing ? @"Pair with your computer" : @"Use your iPhone as a mic"
      detail:sharing ? @"On your computer, choose Connect → Start Sharing."
                     : @"On the same Wi-Fi, open Pomeveil → Settings → Aria → "
                       @"Microphone "
                       @"→ Pair iPhone."
      symbol:@"▂▅█▅▂"
      button:@"Scan pairing code"];
}
- (void)cancel {
  [self reset];
  if ([self presentingViewController])
    [self dismissViewControllerAnimated:YES completion:nil];
}
- (void)fail:(NSString *)reason {
  [self reset];
  emit(web, @"toast", reason);
  [leave setHidden:NO];
  [status setText:@"Connection stopped"];
  [subtitle setText:reason];
}
- (void)scan {
  AVCaptureDevice *device =
      [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
  AVCaptureDeviceInput *input =
      device ? [AVCaptureDeviceInput deviceInputWithDevice:device error:NULL]
             : nil;
  camera = [AVCaptureSession new];
  AVCaptureMetadataOutput *out = [AVCaptureMetadataOutput new];
  if (!input || ![camera canAddInput:input]) {
    [self fail:@"Camera unavailable. Check camera permission."];
    return;
  }
  [camera addInput:input];
  if (![camera canAddOutput:out]) {
    [self fail:@"QR scanner unavailable."];
    return;
  }
  [camera addOutput:out];
  [out setMetadataObjectsDelegate:self queue:dispatch_get_main_queue()];
  [out setMetadataObjectTypes:@[ AVMetadataObjectTypeQRCode ]];
  preview = [AVCaptureVideoPreviewLayer layerWithSession:camera];
  [preview setVideoGravity:AVLayerVideoGravityResizeAspectFill];
  [preview setFrame:[panel bounds]];
  [[panel layer] addSublayer:preview];
  [camera startRunning];
}
- (void)captureOutput:(AVCaptureOutput *)out
    didOutputMetadataObjects:(NSArray *)objects
              fromConnection:(AVCaptureConnection *)c {
  if (phase != Scanning || !camera)
    return;
  NSString *url = [(AVMetadataMachineReadableCodeObject *)[objects firstObject]
      stringValue];
  unsigned port;
  if (!invitation([url UTF8String], &port)) {
    [subtitle setText:@"Scan the QR from your configured laptop."];
    return;
  }
  [self closeCamera];
  origin = [NSString stringWithFormat:@"https://%s:%u", PHONE_HOST, port];
  key = [url substringFromIndex:[url length] - 48];
  NSURLSessionConfiguration *cfg =
      [NSURLSessionConfiguration ephemeralSessionConfiguration];
  [cfg setAllowsCellularAccess:NO];
  session =
      [NSURLSession sessionWithConfiguration:cfg
                                    delegate:self
                               delegateQueue:[NSOperationQueue mainQueue]];
  [self show:Pairing
       title:@"Connecting…"
      detail:@"Allow local network access when prompted."
      symbol:@"•••"
      button:@"Cancel"];
  [self request:@"/pair"
           body:[NSData data]
          reply:^(long code, NSDictionary *data) {
            NSString *token = [data objectForKey:@"key"],
                     *digits = [data objectForKey:@"code"];
            if (code != 200 || ![token isKindOfClass:[NSString class]] ||
                [token length] != 48 ||
                ![digits isKindOfClass:[NSString class]] ||
                [digits length] != 6) {
              [self fail:@"Check Wi-Fi, local network permission and "
                         @"certificate. Generate a fresh QR."];
              return;
            }
            self->key = token;
            self->deadline = [[data objectForKey:@"remaining"] doubleValue] +
                             [[NSDate date] timeIntervalSince1970];
            [self show:Pairing
                 title:@"Compare these six digits"
                detail:@"If they match, approve this request on your computer."
                symbol:digits
                button:@"Cancel"];
            [self poll];
          }];
}
- (void)URLSession:(NSURLSession *)s
    didReceiveChallenge:(NSURLAuthenticationChallenge *)challenge
      completionHandler:(void (^)(NSURLSessionAuthChallengeDisposition,
                                  NSURLCredential *))finish {
  NSURLProtectionSpace *space = [challenge protectionSpace];
  SecTrustRef trust = [space serverTrust];
  if (s == session && trust && [[space host] isEqualToString:@PHONE_HOST] &&
      [[space authenticationMethod]
          isEqualToString:NSURLAuthenticationMethodServerTrust]) {
    NSData *der = nil;
    if (sharing) {
      // A fresh self-signed leaf for every desktop Connect session. Verify
      // its fingerprint out of band before disclosing the invitation.
      NSArray *chain =
          (__bridge_transfer NSArray *)SecTrustCopyCertificateChain(trust);
      SecCertificateRef leaf = (__bridge SecCertificateRef)[chain firstObject];
      NSData *actual =
          leaf ? (__bridge_transfer NSData *)SecCertificateCopyData(leaf) : nil;
      if (!actual || (pinned && ![pinned isEqualToData:actual])) {
        finish(2, nil);
        return;
      }
      if (!pinned) {
        NSString *msg =
            [NSString stringWithFormat:
                          @"Compare every digit with the SHA-256 fingerprint "
                          @"below the QR on your computer.\n\n%@",
                          fingerprint(actual)];
        UIAlertController *alert =
            [UIAlertController alertControllerWithTitle:@"Verify this computer"
                                                message:msg
                                         preferredStyle:1];
        [alert addAction:[UIAlertAction actionWithTitle:@"Cancel"
                                                  style:1
                                                handler:^(UIAlertAction *a) {
                                                  finish(2, nil);
                                                }]];
        [alert
            addAction:[UIAlertAction actionWithTitle:@"Fingerprints match"
                                               style:0
                                             handler:^(UIAlertAction *a) {
                                               if (self->session != s) {
                                                 finish(2, nil);
                                                 return;
                                               }
                                               self->pinned = actual;
                                               [self URLSession:s
                                                   didReceiveChallenge:challenge
                                                     completionHandler:finish];
                                             }]];
        [self presentViewController:alert animated:YES completion:nil];
        return;
      }
      der = pinned;
    } else {
      der = [NSData dataWithContentsOfFile:[[NSBundle mainBundle]
                                               pathForResource:@"Crescent"
                                                        ofType:@"cer"]];
    }
    SecCertificateRef root =
        der ? SecCertificateCreateWithData(NULL, (__bridge CFDataRef)der)
            : NULL;
    if (root) {
      BOOL ok = SecTrustSetAnchorCertificates(
                    trust, (__bridge CFArrayRef) @[ (__bridge id)root ]) == 0 &&
                SecTrustSetAnchorCertificatesOnly(trust, 1) == 0 &&
                SecTrustEvaluateWithError(trust, NULL);
      CFRelease(root);
      if (ok) {
        finish(0, [NSURLCredential credentialForTrust:trust]);
        return;
      }
    }
  }
  finish(2, nil);
}
- (void)URLSession:(NSURLSession *)s
                          task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)r
                    newRequest:(NSURLRequest *)req
             completionHandler:(void (^)(NSURLRequest *))finish {
  finish(nil);
}
- (void)request:(NSString *)path body:(NSData *)body reply:(Reply)reply {
  NSURL *url =
      [NSURL URLWithString:[NSString stringWithFormat:@"%@%@", origin, path]];
  NSMutableURLRequest *req = [NSMutableURLRequest requestWithURL:url];
  [req setTimeoutInterval:phase == Pairing ? 90 : phase == Recording ? 2 : 15];
  if ([path isEqualToString:@"/tabs"])
    [req setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
  [req setValue:[NSString stringWithFormat:@"Bearer %@", key]
      forHTTPHeaderField:@"Authorization"];
  if (body) {
    [req setHTTPMethod:@"POST"];
    [req setHTTPBody:body];
  }
  unsigned current = epoch;
  [[session dataTaskWithRequest:req
              completionHandler:^(NSData *data, NSURLResponse *response,
                                  NSError *err) {
                if (self->epoch != current)
                  return;
                id json = [data length]
                              ? [NSJSONSerialization JSONObjectWithData:data
                                                                options:0
                                                                  error:NULL]
                              : nil;
                reply(err ? 0 : [(NSHTTPURLResponse *)response statusCode],
                      [json isKindOfClass:[NSDictionary class]] ? json : nil);
              }] resume];
}
- (void)publish:(NSDictionary *)data {
  items = data;
  emit(web, @"state", data);
  emit(web, @"deadline", [NSString stringWithFormat:@"%.0f", deadline]);
}
- (void)poll {
  [self request:@"/state"
           body:nil
          reply:^(long code, NSDictionary *data) {
            if (code == 200 && [[data objectForKey:@"pending"] boolValue]) {
              [self performSelector:@selector(poll)
                         withObject:nil
                         afterDelay:.8];
              return;
            }
            BOOL files =
                [[data objectForKey:@"files"] isKindOfClass:[NSArray class]];
            BOOL mic = [[data objectForKey:@"ready"] boolValue];
            if (code != 200 || !(self->sharing ? files : mic)) {
              [self fail:@"Wrong session or expired code. Scan a fresh QR for "
                         @"this feature."];
              return;
            }
            [self ready];
            if (files)
              [self publish:data];
            else
              emit(self->web, @"voice", @"on");
            [self dismissViewControllerAnimated:YES completion:nil];
          }];
}
- (void)checkAudio {
  if (phase != Recording) return;
  double now = [[NSDate date] timeIntervalSince1970];
  if (deadline > 0 && now >= deadline) {
    [self fail:@"The microphone session expired."];
    return;
  }
  if (now - lastAudio > (confirmed ? .8 : 2.0)) {
    [self pause];
    emit(web, @"toast", @"Audio stopped. Check the microphone and Wi-Fi, then restart.");
    return;
  }
  [self performSelector:@selector(checkAudio) withObject:nil afterDelay:.1];
}
- (void)refresh {
  if (phase != Ready || refreshing)
    return;
  if (!sharing) {
    if (deadline > 0 && [[NSDate date] timeIntervalSince1970] >= deadline)
      [self fail:@"The microphone session expired."];
    return;
  }
  refreshing = YES;
  [self request:@"/state"
           body:nil
          reply:^(long code, NSDictionary *data) {
            self->refreshing = NO;
            if (code != 200 || !data) {
              [self fail:@"Session ended. Scan a new code."];
              return;
            }
            if (self->sharing)
              [self publish:data];
          }];
}
- (NSURLSession *)transport {
  return phase == Ready ? session : nil;
}
- (NSMutableURLRequest *)fileRequest:(NSString *)path {
  NSMutableURLRequest *req = [NSMutableURLRequest
      requestWithURL:[NSURL URLWithString:[NSString stringWithFormat:@"%@%@",
                                                                     origin,
                                                                     path]]];
  [req setValue:[NSString stringWithFormat:@"Bearer %@", key]
      forHTTPHeaderField:@"Authorization"];
  [req setTimeoutInterval:90];
  return req;
}
- (void)sendText:(NSString *)text path:(NSString *)path {
  if (phase != Ready || !sharing)
    return;
  [self
      request:path
         body:[text dataUsingEncoding:4]
        reply:^(long code, NSDictionary *data) {
          emit(self->web, @"toast",
               code == 204 ? @"Sent to Pomeveil."
                           : @"Couldn’t send. Check the size and connection.");
        }];
}
- (void)ready {
  if (!sharing)
    emit(web, @"mic", @"off");
  [self show:Ready
       title:@"Connected to Crescent"
      detail:sharing ? @"Choose items to send from Pomeveil."
                     : @"Keep Pomeveil visible while speaking."
      symbol:@"✓"
      button:@"Start microphone"];
}
- (void)send:(NSData *)pcm {
  if (sending) {
    pending = pcm;
    return;
  }
  sending = YES;
  [self request:[NSString stringWithFormat:@"/audio/%u", ++seq]
           body:pcm
          reply:^(long code, NSDictionary *data) {
            self->sending = NO;
            if (code != 204) {
              [self fail:@"Stream interrupted. Check Wi-Fi and pair again."];
              return;
            }
            self->lastAudio = [[NSDate date] timeIntervalSince1970];
            if (!self->confirmed) {
              self->confirmed = YES;
              emit(self->web, @"mic", @"on");
              [self show:Recording title:@"Microphone on"
                   detail:@"Sending live audio over Wi-Fi."
                   symbol:@"▂▅█▅▂" button:@"Stop microphone"];
            }
            NSData *next = self->pending;
            self->pending = nil;
            if (next && self->phase == Recording)
              [self send:next];
          }];
}
- (void)silence {
  if (engine) {
    [engine stop];
    [[engine inputNode] removeTapOnBus:0];
    engine = nil;
    [[AVAudioSession sharedInstance] setActive:NO error:NULL];
  }
  sending = NO;
  pending = nil;
}
- (void)background {
  if (phase == Recording)
    [self pause];
  else if (phase != Ready)
    [self cancel];
  else if (!sharing)
    ++epoch;
}
- (void)pause {

  if (phase != Recording)
    return;
  ++epoch;
  [NSObject cancelPreviousPerformRequestsWithTarget:self];
  [self silence];
  [self ready];
  [self request:[NSString stringWithFormat:@"/audio/%u", ++seq]
           body:[NSData data]
          reply:^(long code, NSDictionary *data){
          }];
}
- (void)record {
  AVAudioSession *audio = [AVAudioSession sharedInstance];
  [audio setPreferredIOBufferDuration:.02 error:NULL];
  if (![audio setCategory:AVAudioSessionCategoryRecord error:NULL] ||
      ![audio setActive:YES error:NULL]) {
    [self fail:@"Could not activate microphone."];
    return;
  }
  AVAudioEngine *next = [AVAudioEngine new];
  AVAudioInputNode *input = [next inputNode];
  AVAudioFormat *fmt = [input outputFormatForBus:0];
  double rate = [fmt sampleRate];
  if (rate < 16000 || ![fmt channelCount]) {
    [audio setActive:NO error:NULL];
    [self fail:@"Choose the built-in iPhone microphone."];
    return;
  }
  __block Frame f = {0};
  unsigned current = ++epoch;
  [input
      installTapOnBus:0
           bufferSize:1024
               format:fmt
                block:^(AVAudioPCMBuffer *buffer, AVAudioTime *time) {
                  float *const *channels = [buffer floatChannelData];
                  if (!channels)
                    return;
                  NSUInteger stride = [buffer stride];
                  unsigned length = [buffer frameLength];
                  for (unsigned i = 0; i < length; i++) {
                    if (!sample(&f, channels[0][i * stride], rate))
                      continue;
                    int peak = 0;
                    for (int j = 0; j < 640; j++) {
                      int value = f.samples[j];
                      if (value < 0)
                        value = -value;
                      if (value > peak)
                        peak = value;
                    }
                    NSData *packet = [NSData dataWithBytes:f.samples
                                                    length:sizeof(f.samples)];
                    dispatch_async(dispatch_get_main_queue(), ^{
                      if (self->epoch != current || self->phase != Recording)
                        return;
                      CGSize size = [self->panel bounds].size;
                      double width =
                          (size.width - 50) * (peak > 8000 ? 1 : peak / 8000.);
                      [self->meter setFrame:box((size.width - width) / 2,
                                                size.height * .76, width, 8)];
                      emit(self->web, @"level",
                           [NSString stringWithFormat:@"%d", peak]);
                      [self send:packet];
                    });
                  }
                }];
  engine = next;
  if (![engine startAndReturnError:NULL]) {
    [self fail:@"Microphone unavailable."];
    return;
  }
  confirmed = NO;
  lastAudio = [[NSDate date] timeIntervalSince1970];
  emit(web, @"mic", @"starting");
  [self show:Recording title:@"Starting microphone…"
       detail:@"Waiting for the first audio frame."
       symbol:@"▂▅█▅▂" button:@"Stop microphone"];
  [self checkAudio];
}
- (void)tap {
  if (phase == Recording) {
    [self pause];
    return;
  }
  if (phase == Scanning || phase == Pairing) {
    [self cancel];
    return;
  }
  BOOL mic = phase == Ready;
  if (!mic)
    [self show:Scanning
         title:sharing ? @"Scan the sharing QR" : @"Scan the microphone QR"
        detail:@"Point the camera at Pomeveil on your laptop."
        symbol:@"•••"
        button:@"Cancel"];
  unsigned current = ++epoch;
  [AVCaptureDevice
      requestAccessForMediaType:mic ? AVMediaTypeAudio : AVMediaTypeVideo
              completionHandler:^(BOOL allowed) {
                dispatch_async(dispatch_get_main_queue(), ^{
                  if (self->epoch != current)
                    return;
                  if (!allowed) {
                    [self
                        fail:
                            @"Allow camera and microphone access in Settings."];
                    return;
                  }
                  if (mic)
                    [self record];
                  else
                    [self scan];
                });
              }];
}
@end

@interface PVDashboard
    : UIViewController <WKScriptMessageHandler, WKNavigationDelegate,
                        UIDocumentPickerDelegate,
                        UIImagePickerControllerDelegate,
                        UINavigationControllerDelegate> {
  WKWebView *web;
  PVPeer *share, *voice;
  UIVisualEffectView *bar;
  UIButton *tabs[5];
  UILabel *tabNames[5];
  UIView *selection;
  long selected;
  NSURL *scratch;
  BOOL saving, transferring;
  UIScrollView *settings;
  UIVisualEffectView *surfaces[2];
  UISegmentedControl *segments[3];
  UISlider *sliders[5];
  UISwitch *switches[4];
  UILabel *largeTitle, *rows[13], *readouts[5], *accentCaption;
  UIButton *swatches[6], *restore;
  long lastBackdrop;
  NSString *lastStyle;
  BOOL still;
}
- (void)background;
- (void)pause;
@end
@implementation PVDashboard
#include "Appearance.inc"
- (void)viewDidLoad {
  [super viewDidLoad];
  WKWebViewConfiguration *config = [WKWebViewConfiguration new];
  [[config userContentController] addScriptMessageHandler:self
                                                     name:@"pomeveil"];
  web = [[WKWebView alloc] initWithFrame:[[self view] bounds]
                           configuration:config];
  [web setNavigationDelegate:self];
  [[self view] addSubview:web];
  [self appearance];
  [self makeBar];
  [self loadDashboard];
}
- (void)loadDashboard {
  NSURL *file =
      [NSURL fileURLWithPath:[[NSBundle mainBundle] pathForResource:@"Dashboard"
                                                             ofType:@"html"]];
  [web loadFileURL:file allowingReadAccessToURL:file];
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view {
  [self pause];
  [self loadDashboard];
}
- (void)webView:(WKWebView *)view
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))reply {
  NSURL *url = [[action request] URL];
  reply([url isFileURL] &&
                [[url lastPathComponent] isEqualToString:@"Dashboard.html"]
            ? 1
            : 0);
}
- (id)material {
  Class glass = NSClassFromString(@"UIGlassEffect");
  if ([glass respondsToSelector:@selector(effectWithStyle:)])
    return [glass effectWithStyle:0];
  return [UIBlurEffect effectWithStyle:8];
}
- (void)makeBar {
  bar = [[UIVisualEffectView alloc] initWithEffect:[self material]];
  [[bar layer] setCornerRadius:32];
  [bar setClipsToBounds:YES];
  [[self view] addSubview:bar];
  selection = [UIView new];
  [[selection layer] setCornerRadius:26];
  [[bar contentView] addSubview:selection];
  NSArray *symbols = @[
    @"house.fill", @"note.text", @"arrow.left.arrow.right", @"waveform",
    @"gearshape.fill"
  ];
  NSArray *labels = @[ @"Home", @"Notes", @"Share", @"Aria", @"Settings" ];
  for (int i = 0; i < 5; i++) {
    UIButton *b = tabs[i] = [UIButton buttonWithType:1];
    [b setTag:i];
    [b setImage:[UIImage systemImageNamed:[symbols objectAtIndex:i]]
        forState:0];
    [b setAccessibilityLabel:[labels objectAtIndex:i]];
    [b setImageEdgeInsets:(UIEdgeInsets){-14, 0, 14, 0}];
    tabNames[i] = text(b, [labels objectAtIndex:i], 10, .30, 0);
    [tabNames[i] setNumberOfLines:1];
    [b addTarget:self action:@selector(navigate:) forControlEvents:64];
    [[bar contentView] addSubview:b];
  }
  [self selectTab:0];
}
- (void)viewDidLayoutSubviews {
  [super viewDidLayoutSubviews];
  CGSize size = [[self view] bounds].size;
  UIEdgeInsets safe = [[self view] safeAreaInsets];
  [web setFrame:[[self view] bounds]];
  [self layoutSettings:size safe:safe];
  double w = size.width - 32;
  if (w > 470)
    w = 470;
  [bar setFrame:box((size.width - w) / 2, size.height - safe.bottom - 72, w,
                    64)];
  double step = (w - 12) / 5.;
  for (int i = 0; i < 5; i++) {
    [tabs[i] setFrame:box(6 + i * step, 6, step, 52)];
    [tabNames[i] setFrame:box(0, 32, step, 15)];
  }
  [selection setFrame:box(6 + selected * step, 6, step, 52)];
}
- (void)selectTab:(long)n {
  if (n < 0 || n > 4)
    return;
  selected = n;
  [settings setHidden:n != 4];
  [web setUserInteractionEnabled:n != 4];

  for (int i = 0; i < 5; i++) {
    UIColor *ink = i == n ? [UIColor labelColor] : [UIColor secondaryLabelColor];
    [tabs[i] setSelected:i == n];
    [tabs[i] setTintColor:ink];
    [tabNames[i] setTextColor:ink];
  }
  double step = ([bar bounds].size.width - 12) / 5;
  if (step > 0)
    [UIView
        animateWithDuration:still ? 0 : .24
                 animations:^{
                   [self->selection setFrame:box(6 + n * step, 6, step, 52)];
                 }];
  [[self view] setNeedsLayout];
}
- (void)navigate:(UIButton *)button {
  [self selectTab:[button tag]];
  emit(web, @"navigate", [NSString stringWithFormat:@"%ld", selected]);
}
- (void)connect:(BOOL)isShare {
  if ([self presentedViewController])
    return;
  PVPeer *peer = [PVPeer new];
  peer->web = web;
  peer->sharing = isShare;
  if (isShare) {
    [share reset];
    share = peer;
  } else {
    [voice reset];
    voice = peer;
  }
  [peer setModalInPresentation:YES];
  [self presentViewController:peer
                     animated:YES
                   completion:^{
                     [peer tap];
                   }];
}
- (void)pause {
  [voice pause];
}
- (void)background {
  [share background];
  [voice background];
}
- (void)battery {
  UIDevice *device = [UIDevice currentDevice];
  [device setBatteryMonitoringEnabled:YES];
  float level = [device batteryLevel];
  emit(web, @"battery",
       [NSString stringWithFormat:@"%.0f", level < 0 ? -1 : level * 100]);
}
- (void)userContentController:(WKUserContentController *)user
      didReceiveScriptMessage:(WKScriptMessage *)msg {
  if (![[msg frameInfo] isMainFrame] ||
      ![[msg body] isKindOfClass:[NSDictionary class]])
    return;
  NSString *action = [[msg body] objectForKey:@"action"],
           *v = [[msg body] objectForKey:@"value"];
  if (![action isKindOfClass:[NSString class]] ||
      ![v isKindOfClass:[NSString class]])
    return;
  NSUserDefaults *prefs = [NSUserDefaults standardUserDefaults];
  if ([action isEqualToString:@"boot"]) {
    emit(web,@"local",@[[prefs stringForKey:@"settings"]?:@"",[prefs stringForKey:@"draft"]?:[prefs stringForKey:@"save"]?:@"",[prefs stringForKey:@"picture"]?:@""]);
    [self battery];
    [share refresh];
    [voice refresh];
    if ([voice transport])
      emit(web, @"voice", @"on");
  } else if ([action isEqualToString:@"tab"]) {
    const char *s = [v UTF8String];
    if (s && *s)
      [self selectTab:*s - '0'];
  } else if ([action isEqualToString:@"appearance"]) {
    id values = [NSJSONSerialization JSONObjectWithData:[v dataUsingEncoding:4]
                                                options:0
                                                  error:NULL];
    if ([values isKindOfClass:[NSArray class]])
      [self updateSettings:values];
  } else if ([action isEqualToString:@"style"]) {
    if ([lastStyle isEqualToString:v])
      return;
    lastStyle = v;
    const char *s = [v UTF8String];
    if (!s || [v length] != 9)
      return;
    [self setOverrideUserInterfaceStyle:s[0] == '1' ? 2 : 1];
    still = s[8] == '1';
    BOOL flat = s[1] == '1';
    [bar setEffect:flat ? nil : [self material]];
    [bar setBackgroundColor:flat ? [UIColor systemBackgroundColor]
                                 : [UIColor clearColor]];
    int color = 0;
    for (int i = 2; i < 8; i++) {
      int n = s[i] >= 'a' ? s[i] - 'a' + 10 : s[i] - '0';
      if (n < 0 || n > 15)
        return;
      color = color * 16 + n;
    }
    for (int j = 0; j < 2; j++) {
      [surfaces[j] setEffect:flat ? nil : [self material]];
      [surfaces[j] setBackgroundColor:flat ? [UIColor systemBackgroundColor]
                                           : [UIColor clearColor]];
    }
    for (int j = 0; j < 5; j++)
      [sliders[j] setMinimumTrackTintColor:rgb(color)];
    for (int j = 0; j < 4; j++)
      [switches[j] setOnTintColor:rgb(color)];
    [restore setTintColor:[UIColor labelColor]];
    [selection setBackgroundColor:[rgb(color) colorWithAlphaComponent:.30]];
  } else if ([action isEqualToString:@"pair"]) {
    [self connect:YES];
  } else if ([action isEqualToString:@"pairAudio"]) {
    [self connect:NO];
  } else if ([action isEqualToString:@"disconnect"]) {
    [share reset];
    share = nil;
  } else if ([action isEqualToString:@"endAudio"]) {
    [voice reset];
    voice = nil;
  } else if ([action isEqualToString:@"mic"]) {
    if (voice)
      [voice tap];
  } else if ([action isEqualToString:@"refresh"]) {
    [share refresh];
    [voice refresh];
    [self battery];
  } else if ([action isEqualToString:@"save"] ||
             [action isEqualToString:@"draft"] ||
             [action isEqualToString:@"settings"] ||
             [action isEqualToString:@"picture"]) {
    if ([v length] > 3000000) {
      emit(web, @"toast", @"That item is too large to save.");
      return;
    }
    [prefs setObject:v forKey:action];
    if ([action isEqualToString:@"save"]) {
      [prefs setObject:v forKey:@"draft"];
      emit(web, @"saved", @"");
    }
  } else if ([action isEqualToString:@"export"]) {
    if ([v length] && ![self presentedViewController]) {
      UIActivityViewController *sheet =
          [[UIActivityViewController alloc] initWithActivityItems:@[ v ]
                                            applicationActivities:nil];
      [self presentViewController:sheet animated:YES completion:nil];
    }
  } else if ([action isEqualToString:@"copy"]) {
    [[UIPasteboard generalPasteboard] setString:v];
    emit(web, @"toast", @"Copied");
  } else if ([action isEqualToString:@"paste"]) {
    NSString *value = [[UIPasteboard generalPasteboard] string];
    if ([value length])
      emit(web, [v isEqualToString:@"links"] ? @"pasteLinks" : @"pasteClip",
           value);
    else
      emit(web, @"toast", @"No text on the clipboard.");
  } else if ([action isEqualToString:@"open"]) {
    NSURL *url = [NSURL URLWithString:v];
    if (([[url scheme] isEqualToString:@"https"] ||
         [[url scheme] isEqualToString:@"http"]) &&
        [url host] && ![url user] && ![url password])
      [[UIApplication sharedApplication] openURL:url
                                         options:[NSDictionary new]
                               completionHandler:nil];
  } else if ([action isEqualToString:@"clip"] ||
             [action isEqualToString:@"note"] ||
             [action isEqualToString:@"tabs"]) {
    [share sendText:v
               path:[action isEqualToString:@"tabs"] ? @"/tabs" : @"/clip"];
  } else if ([action isEqualToString:@"upload"] ||
             [action isEqualToString:@"download"]) {
    if (![share transport] || transferring || [self presentedViewController]) {
      emit(web, @"toast", @"Check your connection or wait for the transfer.");
      return;
    }
    if ([action isEqualToString:@"upload"]) {
      UIDocumentPickerViewController *picker =
          [[UIDocumentPickerViewController alloc]
              initWithDocumentTypes:@[ @"public.data" ]
                             inMode:0];
      [picker setDelegate:self];
      saving = NO;
      [self presentViewController:picker animated:YES completion:nil];
    } else
      [self download:v];
  }
}
- (void)cleanup {
  if (scratch)
    [[NSFileManager defaultManager] removeItemAtURL:scratch error:NULL];
  saving = NO;
  scratch = nil;
}
- (void)documentPickerWasCancelled:
    (UIDocumentPickerViewController *)controller {
  [self cleanup];
}
- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray *)urls {
  if (saving) {
    [self cleanup];
    return;
  }
  NSURL *file = [urls firstObject];
  NSURLSession *transport = [share transport];
  if (!file || !transport)
    return;
  NSString *name = [[file lastPathComponent]
      stringByAddingPercentEncodingWithAllowedCharacters:
          [NSCharacterSet alphanumericCharacterSet]];
  NSMutableURLRequest *req =
      [share fileRequest:[NSString stringWithFormat:@"/upload/%@", name]];
  [req setHTTPMethod:@"PUT"];
  transferring = YES;
  emit(web, @"toast", @"Sending file…");
  [[transport
      uploadTaskWithRequest:req
                   fromFile:file
          completionHandler:^(NSData *d, NSURLResponse *r, NSError *err) {
            self->transferring = NO;

            emit(self->web, @"toast",
                 !err && [(NSHTTPURLResponse *)r statusCode] == 201
                     ? @"Sent. Save it in File Sharing on Linux."
                     : @"Upload failed. Check size and connection.");
          }] resume];
}
- (void)download:(NSString *)identifier {
  if (!share)
    return;
  NSArray *files = [share->items objectForKey:@"files"];
  for (NSUInteger i = 0; i < [files count]; i++) {
    NSDictionary *entry = [files objectAtIndex:i];
    if (![[entry objectForKey:@"id"] isEqualToString:identifier])
      continue;
    NSString *name = [[entry objectForKey:@"name"] lastPathComponent];
    if (![name length] || [name hasPrefix:@"."])
      return;
    NSURLSession *transport = [share transport];
    NSMutableURLRequest *req = [share
        fileRequest:[NSString stringWithFormat:@"/download/%@", identifier]];
    transferring = YES;
    emit(web, @"toast", @"Receiving file…");
    [[transport
        downloadTaskWithRequest:req
              completionHandler:^(NSURL *temp, NSURLResponse *r, NSError *err) {
                self->transferring = NO;
                if (err || [(NSHTTPURLResponse *)r statusCode] != 200 ||
                    transport != [self->share transport]) {
                  emit(self->web, @"toast", @"Download unavailable.");
                  return;
                }
                NSFileManager *fm = [NSFileManager defaultManager];
                self->scratch = [[NSURL fileURLWithPath:NSTemporaryDirectory()]
                    URLByAppendingPathComponent:[[NSUUID UUID] UUIDString]];
                NSURL *dest = [self->scratch URLByAppendingPathComponent:name];
                if (![fm createDirectoryAtURL:self->scratch
                        withIntermediateDirectories:NO
                                         attributes:nil
                                              error:NULL] ||
                    ![fm moveItemAtURL:temp toURL:dest error:NULL]) {
                  [self cleanup];
                  emit(self->web, @"toast", @"Could not save that file.");
                  return;
                }
                self->saving = YES;
                UIDocumentPickerViewController *picker =
                    [[UIDocumentPickerViewController alloc]
                        initForExportingURLs:@[ dest ]
                                      asCopy:YES];
                [picker setDelegate:self];
                [self presentViewController:picker animated:YES completion:nil];
              }] resume];
    break;
  }
}
@end
@interface PVApp : UIResponder <UIApplicationDelegate> {
  UIWindow *window;
  PVDashboard *dashboard;
}
@end
@implementation PVApp
- (BOOL)application:(UIApplication *)app
    didFinishLaunchingWithOptions:(NSDictionary *)options {
  window = [[UIWindow alloc] initWithFrame:[[UIScreen mainScreen] bounds]];
  dashboard = [PVDashboard new];
  [window setRootViewController:dashboard];
  [window makeKeyAndVisible];
  return YES;
}
- (void)applicationDidEnterBackground:(UIApplication *)app {
  [dashboard background];
}
- (void)applicationWillResignActive:(UIApplication *)app {
  [dashboard pause];
}
@end
int main(int argc, char **argv) {
  @autoreleasepool {
    return UIApplicationMain(argc, argv, nil, NSStringFromClass([PVApp class]));
  }
}
