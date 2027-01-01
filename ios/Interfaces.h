// Declarations of the public Apple APIs used by Pomeveil's Linux cross-build.
// All implementations come from the system frameworks on the phone.
#ifdef __APPLE__
#if __has_include(<UIKit/UIKit.h>)
#import <AVFoundation/AVFoundation.h>
#import <CommonCrypto/CommonDigest.h>
#import <Security/Security.h>
#import <UIKit/UIKit.h>
#import <WebKit/WebKit.h>
#define ARIA_SDK 1
#endif
#endif
#ifndef ARIA_SDK
typedef _Bool BOOL;
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)
#define NULL ((void *)0)
typedef unsigned long NSUInteger;
typedef double CGFloat;
typedef struct CGPoint {
  double x, y;
} CGPoint;
typedef struct CGSize {
  double width, height;
} CGSize;
typedef struct CGRect {
  CGPoint origin;
  CGSize size;
} CGRect;
typedef struct UIEdgeInsets {
  double top, left, bottom, right;
} UIEdgeInsets;
typedef const void *CFDataRef, *CFArrayRef;
typedef struct __SecTrust *SecTrustRef;
typedef struct __SecCertificate *SecCertificateRef;
typedef void *dispatch_queue_t;
extern void *_dispatch_main_q;
#define dispatch_get_main_queue() ((dispatch_queue_t) & _dispatch_main_q)
extern void dispatch_async(dispatch_queue_t, void (^)(void));
extern SecCertificateRef SecCertificateCreateWithData(void *, CFDataRef);
extern int SecTrustSetAnchorCertificates(SecTrustRef, CFArrayRef);
extern int SecTrustSetAnchorCertificatesOnly(SecTrustRef, unsigned char);
extern unsigned char SecTrustEvaluateWithError(SecTrustRef, void *);
extern void CFRelease(const void *);
@class NSString, NSArray, NSDictionary, NSError, NSURL, NSData,
    NSOperationQueue, NSURLSession, NSURLSessionTask, NSURLResponse,
    NSURLCredential;
__attribute__((objc_root_class))
@interface NSObject
+ (id)alloc;
+ (instancetype)new;
+ (Class)class;
- (BOOL)isKindOfClass:(Class)c;
- (void)performSelector:(SEL)s withObject:(id)obj afterDelay:(double)n;
+ (void)cancelPreviousPerformRequestsWithTarget:(id)t;
@end
@interface NSString : NSObject
+ (instancetype)stringWithFormat:(NSString *)f, ...;
- (BOOL)isEqualToString:(NSString *)s;
- (BOOL)hasPrefix:(NSString *)s;
- (NSString *)substringFromIndex:(NSUInteger)i;
- (NSUInteger)length;
- (const char *)UTF8String;
@end
@interface NSArray : NSObject
+ (instancetype)arrayWithObjects:(const id[])obj count:(NSUInteger)n;
- (id)firstObject;
@end
@interface NSDictionary : NSObject
- (id)objectForKey:(id)key;
@end
@interface NSNumber : NSObject
- (BOOL)boolValue;
@end
@interface NSData : NSObject
+ (instancetype)data;
+ (instancetype)dataWithBytes:(const void *)p length:(NSUInteger)n;
+ (instancetype)dataWithContentsOfFile:(NSString *)p;
- (NSUInteger)length;
@end
@interface NSBundle : NSObject
+ (instancetype)mainBundle;
- (NSString *)pathForResource:(NSString *)name ofType:(NSString *)ext;
@end
@interface NSJSONSerialization : NSObject
+ (id)JSONObjectWithData:(NSData *)d options:(NSUInteger)o error:(NSError **)e;
@end
@interface NSOperationQueue : NSObject
+ (instancetype)mainQueue;
@end
@interface NSURL : NSObject
+ (instancetype)URLWithString:(NSString *)s;
@end
@interface NSMutableURLRequest : NSObject
+ (instancetype)requestWithURL:(NSURL *)u;
- (void)setHTTPMethod:(NSString *)m;
- (void)setHTTPBody:(NSData *)data;
- (void)setValue:(NSString *)s forHTTPHeaderField:(NSString *)h;
- (void)setTimeoutInterval:(double)t;
@end
@interface NSURLRequest : NSObject
@end
@interface NSURLResponse : NSObject
@end
@interface NSHTTPURLResponse : NSURLResponse
- (long)statusCode;
@end
@interface NSURLSessionConfiguration : NSObject
+ (instancetype)ephemeralSessionConfiguration;
- (void)setAllowsCellularAccess:(BOOL)v;
@end
@interface NSURLSessionTask : NSObject
- (void)resume;
@end
@protocol NSURLSessionTaskDelegate
@end
@interface NSURLSession : NSObject
+ (instancetype)sessionWithConfiguration:(NSURLSessionConfiguration *)c
                                delegate:(id)d
                           delegateQueue:(NSOperationQueue *)q;
- (NSURLSessionTask *)dataTaskWithRequest:(id)r
                        completionHandler:
                            (void (^)(NSData *, NSURLResponse *, NSError *))f;
- (void)invalidateAndCancel;
@end
@interface NSURLProtectionSpace : NSObject
- (SecTrustRef)serverTrust;
- (NSString *)authenticationMethod;
- (NSString *)host;
@end
extern NSString *const NSURLAuthenticationMethodServerTrust;
@interface NSURLAuthenticationChallenge : NSObject
- (NSURLProtectionSpace *)protectionSpace;
@end
typedef long NSURLSessionAuthChallengeDisposition;
@interface NSURLCredential : NSObject
+ (instancetype)credentialForTrust:(SecTrustRef)t;
@end
@interface UIColor : NSObject
+ (instancetype)colorWithRed:(double)r
                       green:(double)g
                        blue:(double)b
                       alpha:(double)a;
@end
@interface UIFont : NSObject
+ (instancetype)systemFontOfSize:(double)n weight:(double)w;
@end
@interface CALayer : NSObject
- (void)setCornerRadius:(double)n;
- (void)addSublayer:(CALayer *)l;
- (void)setFrame:(CGRect)r;
- (void)removeFromSuperlayer;
@end
@interface UIView : NSObject
- (void)setBackgroundColor:(UIColor *)c;
- (void)setFrame:(CGRect)f;
- (CGRect)bounds;
- (UIEdgeInsets)safeAreaInsets;
- (void)addSubview:(UIView *)v;
- (CALayer *)layer;
- (void)setHidden:(BOOL)v;
- (void)setClipsToBounds:(BOOL)v;
@end
@interface UILabel : UIView
- (void)setText:(NSString *)t;
- (void)setFont:(UIFont *)f;
- (void)setTextColor:(UIColor *)c;
- (void)setTextAlignment:(long)n;
- (void)setNumberOfLines:(long)n;
@end
@interface UIButton : UIView
+ (instancetype)buttonWithType:(long)t;
- (void)setTitle:(NSString *)t forState:(NSUInteger)s;
- (void)setTitleColor:(UIColor *)c forState:(NSUInteger)s;
- (UILabel *)titleLabel;
- (void)addTarget:(id)t action:(SEL)a forControlEvents:(NSUInteger)e;
@end
@interface UIViewController : NSObject
- (UIView *)view;
- (void)viewDidLoad;
- (void)viewDidLayoutSubviews;
@end
@interface UIResponder : NSObject
@end
@protocol UIApplicationDelegate
@end
@interface UIApplication : NSObject
+ (instancetype)sharedApplication;
- (void)setIdleTimerDisabled:(BOOL)flag;
@end
@interface UIScreen : NSObject
+ (instancetype)mainScreen;
- (CGRect)bounds;
@end
@interface UIWindow : UIView
- (instancetype)initWithFrame:(CGRect)r;
- (void)setRootViewController:(UIViewController *)vc;
- (void)makeKeyAndVisible;
@end
extern NSString *NSStringFromClass(Class);
extern int UIApplicationMain(int, char **, NSString *, NSString *);
extern NSString *const AVMediaTypeVideo,
    *const AVMediaTypeAudio, *const AVMetadataObjectTypeQRCode,
                                 *const AVLayerVideoGravityResizeAspectFill,
                                     *const AVAudioSessionCategoryRecord;
@interface AVCaptureDevice : NSObject
+ (void)requestAccessForMediaType:(NSString *)type
                completionHandler:(void (^)(BOOL))f;
+ (instancetype)defaultDeviceWithMediaType:(NSString *)type;
@end
@interface AVCaptureDeviceInput : NSObject
+ (instancetype)deviceInputWithDevice:(AVCaptureDevice *)device
                                error:(NSError **)err;
@end
@protocol AVCaptureMetadataOutputObjectsDelegate
@end
@interface AVCaptureOutput : NSObject
@end
@interface AVCaptureConnection : NSObject
@end
@interface AVCaptureMetadataOutput : AVCaptureOutput
- (void)setMetadataObjectsDelegate:(id)d queue:(dispatch_queue_t)q;
- (void)setMetadataObjectTypes:(NSArray *)types;
@end
@interface AVMetadataMachineReadableCodeObject : NSObject
- (NSString *)stringValue;
@end
@interface AVCaptureSession : NSObject
- (BOOL)canAddInput:(id)i;
- (BOOL)canAddOutput:(id)o;
- (void)addInput:(id)i;
- (void)addOutput:(id)o;
- (void)startRunning;
- (void)stopRunning;
@end
@interface AVCaptureVideoPreviewLayer : CALayer
+ (instancetype)layerWithSession:(AVCaptureSession *)s;
- (void)setVideoGravity:(NSString *)s;
@end
@interface AVAudioSession : NSObject
+ (instancetype)sharedInstance;
- (BOOL)setCategory:(NSString *)c error:(NSError **)e;
- (BOOL)setActive:(BOOL)b error:(NSError **)e;
- (BOOL)setPreferredIOBufferDuration:(double)d error:(NSError **)e;
@end
@interface AVAudioFormat : NSObject
- (double)sampleRate;
- (unsigned)channelCount;
@end
@interface AVAudioPCMBuffer : NSObject
- (float *const *)floatChannelData;
- (unsigned)frameLength;
- (NSUInteger)stride;
@end
@interface AVAudioTime : NSObject
@end
@interface AVAudioInputNode : NSObject
- (AVAudioFormat *)outputFormatForBus:(NSUInteger)b;
- (void)installTapOnBus:(NSUInteger)b
             bufferSize:(unsigned)n
                 format:(AVAudioFormat *)f
                  block:(void (^)(AVAudioPCMBuffer *, AVAudioTime *))block;
- (void)removeTapOnBus:(NSUInteger)b;
@end
@interface AVAudioEngine : NSObject
- (AVAudioInputNode *)inputNode;
- (BOOL)startAndReturnError:(NSError **)e;
- (void)stop;
@end
#endif
#ifndef ARIA_SDK
extern unsigned char *CC_SHA256(const void *, unsigned int, unsigned char *);
extern CFDataRef SecCertificateCopyData(SecCertificateRef);
extern CFArrayRef SecTrustCopyCertificateChain(SecTrustRef);
extern Class NSClassFromString(NSString *);
extern NSString *NSTemporaryDirectory(void);
@interface NSObject (Methods)
+ (BOOL)respondsToSelector:(SEL)sel;
@end
@interface NSArray (Index)
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)i;
@end
@interface NSData (Binary)
- (const void *)bytes;
- (BOOL)isEqualToData:(NSData *)data;
@end
@interface NSJSONSerialization (Write)
+ (NSData *)dataWithJSONObject:(id)obj
                       options:(NSUInteger)opt
                         error:(NSError **)error;
@end
@interface NSCharacterSet : NSObject
+ (instancetype)alphanumericCharacterSet;
@end
@interface NSString (Text)
- (instancetype)initWithData:(NSData *)data encoding:(NSUInteger)enc;
- (NSData *)dataUsingEncoding:(NSUInteger)enc;
- (NSString *)stringByAddingPercentEncodingWithAllowedCharacters:
    (NSCharacterSet *)set;
- (NSString *)lastPathComponent;
@end
@interface NSURL (Local)
+ (instancetype)fileURLWithPath:(NSString *)path;
- (NSString *)lastPathComponent;
- (NSURL *)URLByAppendingPathComponent:(NSString *)name;
- (BOOL)isFileURL;
- (NSString *)scheme;
- (NSString *)host;
- (NSString *)user;
- (NSString *)password;
@end
@interface NSFileManager : NSObject
+ (instancetype)defaultManager;
- (BOOL)moveItemAtURL:(NSURL *)from toURL:(NSURL *)to error:(NSError **)e;
- (BOOL)removeItemAtURL:(NSURL *)url error:(NSError **)e;
- (BOOL)createDirectoryAtURL:(NSURL *)url
    withIntermediateDirectories:(BOOL)create
                     attributes:(NSDictionary *)attr
                          error:(NSError **)e;
@end
@interface NSUUID : NSObject
+ (instancetype)UUID;
- (NSString *)UUIDString;
@end
@interface NSUserDefaults : NSObject
+ (instancetype)standardUserDefaults;
- (NSString *)stringForKey:(NSString *)key;
- (void)setObject:(id)obj forKey:(NSString *)key;
@end
@interface NSURLSession (Files)
- (NSURLSessionTask *)uploadTaskWithRequest:(id)req
                                   fromFile:(NSURL *)file
                          completionHandler:
                              (void (^)(NSData *, NSURLResponse *, NSError *))f;
- (NSURLSessionTask *)
    downloadTaskWithRequest:(id)req
          completionHandler:(void (^)(NSURL *, NSURLResponse *, NSError *))f;
@end
@interface UIApplication (Links)
- (void)openURL:(NSURL *)url
              options:(NSDictionary *)opts
    completionHandler:(void (^)(BOOL))handler;
@end
@interface NSDictionary (Init)
+ (instancetype)dictionaryWithObjects:(const id[])values
                              forKeys:(const id[])keys
                                count:(NSUInteger)count;
@end
@interface UIViewController (Presentation)
- (void)presentViewController:(UIViewController *)c
                     animated:(BOOL)animated
                   completion:(void (^)(void))f;
- (void)dismissViewControllerAnimated:(BOOL)animated
                           completion:(void (^)(void))f;
- (void)setModalInPresentation:(BOOL)b;
- (void)setOverrideUserInterfaceStyle:(long)style;
- (UIViewController *)presentingViewController;
- (UIViewController *)presentedViewController;
@end
@interface UIAlertAction : NSObject
+ (instancetype)actionWithTitle:(NSString *)s
                          style:(long)style
                        handler:(void (^)(UIAlertAction *))block;
@end
@interface UIAlertController : UIViewController
+ (instancetype)alertControllerWithTitle:(NSString *)title
                                 message:(NSString *)msg
                          preferredStyle:(long)style;
- (void)addAction:(UIAlertAction *)a;
@end
@protocol UIDocumentPickerDelegate
@end
@interface UIDocumentPickerViewController : UIViewController
- (instancetype)initWithDocumentTypes:(NSArray *)types inMode:(NSUInteger)m;
- (instancetype)initForExportingURLs:(NSArray *)urls asCopy:(BOOL)c;
- (void)setDelegate:(id)d;
@end
@interface UIPasteboard : NSObject
+ (instancetype)generalPasteboard;
- (void)setString:(NSString *)s;
- (NSString *)string;
@end
@interface UIDevice : NSObject
+ (instancetype)currentDevice;
- (void)setBatteryMonitoringEnabled:(BOOL)enabled;
- (float)batteryLevel;
@end
@interface UIImage : NSObject
+ (instancetype)systemImageNamed:(NSString *)name;
@end
@interface UIColor (System)
- (instancetype)colorWithAlphaComponent:(double)a;
+ (instancetype)labelColor;
+ (instancetype)secondaryLabelColor;
+ (instancetype)systemBackgroundColor;
+ (instancetype)clearColor;
@end
@interface UIView (PV)
- (void)setTintColor:(UIColor *)c;
- (void)setTag:(long)n;
- (long)tag;
- (void)setOpaque:(BOOL)b;
- (void)setNeedsLayout;
@end
@interface UIButton (Symbols)
- (void)setImageEdgeInsets:(UIEdgeInsets)insets;
- (void)setSelected:(BOOL)selected;
- (void)setImage:(UIImage *)img forState:(NSUInteger)state;
- (void)setAccessibilityLabel:(NSString *)label;
@end
@interface UIBlurEffect : NSObject
+ (instancetype)effectWithStyle:(long)s;
@end
@interface UIVisualEffectView : UIView
- (instancetype)initWithEffect:(id)effect;
- (void)setEffect:(id)effect;
- (UIView *)contentView;
@end
@interface WKFrameInfo : NSObject
- (BOOL)isMainFrame;
@end
@interface WKScriptMessage : NSObject
- (id)body;
- (WKFrameInfo *)frameInfo;
@end
@protocol WKScriptMessageHandler
@end
@protocol WKNavigationDelegate
@end
@interface WKUserContentController : NSObject
- (void)addScriptMessageHandler:(id)handler name:(NSString *)name;
@end
@interface WKWebViewConfiguration : NSObject
- (WKUserContentController *)userContentController;
@end
@interface WKNavigationAction : NSObject
- (NSURLRequest *)request;
@end
@interface NSURLRequest (PV)
- (NSURL *)URL;
@end
@interface WKWebView : UIView
- (instancetype)initWithFrame:(CGRect)frame
                configuration:(WKWebViewConfiguration *)configuration;
- (void)setNavigationDelegate:(id)d;
- (id)loadFileURL:(NSURL *)url allowingReadAccessToURL:(NSURL *)read;
- (void)evaluateJavaScript:(NSString *)script
         completionHandler:(void (^)(id, NSError *))completion;
@end
typedef long WKNavigationActionPolicy;
#endif
#ifndef ARIA_SDK
@interface NSDate : NSObject
+ (instancetype)date;
- (double)timeIntervalSince1970;
@end
@interface NSNumber (PV)
- (double)doubleValue;
@end
#endif
#ifndef ARIA_SDK
@interface UIScrollView : UIView
- (void)setContentSize:(CGSize)size;
- (void)setContentInsetAdjustmentBehavior:(long)mode;
@end
@interface UIControl : UIView
- (void)addTarget:(id)t action:(SEL)a forControlEvents:(NSUInteger)e;
- (void)setAccessibilityLabel:(NSString *)s;
@end
@interface UISlider : UIControl
- (void)setMaximumValue:(float)v;
- (void)setValue:(float)v;
- (float)value;
- (void)setMinimumTrackTintColor:(UIColor *)color;
- (BOOL)isTracking;
@end
@interface UISwitch : UIControl
- (void)setOn:(BOOL)v;
- (BOOL)isOn;
- (void)setOnTintColor:(UIColor *)v;
@end
@interface UISegmentedControl : UIControl
- (instancetype)initWithItems:(NSArray *)items;
- (void)setSelectedSegmentIndex:(long)i;
- (long)selectedSegmentIndex;
@end
@interface UIView (PVStyle)
- (void)setAlpha:(double)value;
- (void)setUserInteractionEnabled:(BOOL)v;
+ (void)animateWithDuration:(double)d animations:(void (^)(void))changes;
@end
@interface CALayer (Border)
- (void)setBorderColor:(const void *)color;
- (void)setBorderWidth:(double)width;
@end
@interface UIColor (PVColor)
- (const void *)CGColor;
@end
@interface NSString (PVNumber)
- (long)integerValue;
@end
@interface NSNumber (PVFloat)
- (long)integerValue;
@end
@protocol UIImagePickerControllerDelegate
@end
@protocol UINavigationControllerDelegate
@end
@interface UIImagePickerController : UIViewController
- (void)setDelegate:(id)d;
@end
extern NSString *const UIImagePickerControllerOriginalImage;
extern NSData *UIImageJPEGRepresentation(UIImage *, double);
@interface NSData (PVText)
- (NSString *)base64EncodedStringWithOptions:(NSUInteger)o;
@end
#endif
#ifndef ARIA_SDK
@interface UIActivityViewController : UIViewController
- (instancetype)initWithActivityItems:(NSArray *)items
                applicationActivities:(NSArray *)activities;
@end
#endif
