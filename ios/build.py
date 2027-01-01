"""Linux cross-build. Creates only linker interfaces, never embeds system libraries."""
import subprocess as sp, pathlib, plistlib, zipfile, ipaddress, sys, os, tempfile
from collections import defaultdict
from bundle import bundle
P=pathlib.Path
root=P(__file__).resolve().parent.parent
host=str(ipaddress.IPv4Address(sys.argv[1]))
cert=P(os.getenv('XDG_DATA_HOME',P.home()/'.local/share'))/'pomeveil/mic-tls'/host/'root.cer'
out=root/'target/aria'
out.mkdir(exist_ok=True,parents=True)
os.chdir(root/'ios')
def run(*args):
    sp.run(args,check=True)
def library(sym):
    name=sym.split('$_')[-1]
    if name.startswith('WK'):return 'WebKit'
    if name.startswith('_CC_'):return 'libSystem.B'
    if name.startswith(('UI','_UI')):return 'UIKit'
    if name.startswith(('AV','_AV')):return 'AVFoundation'
    if name.startswith(('_CF','___CF')):return 'CoreFoundation'
    if name.startswith('NS') and name not in ('NSObject',):return 'Foundation'
    if name.startswith('_NS'):return 'Foundation'
    if name.startswith('_Sec'):return 'Security'
    if 'objc' in name or name=='NSObject':return 'libobjc.A'
    if name.startswith(('__NSConcrete','__Block','__Unwind','___stack_','__dispatch','_dispatch','_bzero','_mem')):return 'libSystem.B'
    raise ValueError(sym)
with tempfile.TemporaryDirectory() as tmp:
    tmp=P(tmp)
    app=tmp/'Payload/Pomeveil.app'
    app.mkdir(parents=True)
    (app/'Crescent.cer').write_bytes(cert.read_bytes())
    (app/'Dashboard.html').write_text(bundle())
    obj=tmp/'Pomeveil.o'
    run('clang','-target','arm64-apple-ios16.0','-fobjc-arc','-fblocks','-Oz','-Wall','-Werror',f'-DPHONE_HOST="{host}"','-c','Pomeveil.m','-o',obj)
    imports=defaultdict(list)
    for sym in sp.check_output(['llvm-nm','-u',obj],text=True).split():
        imports[library(sym)].append(sym)
    links=[]
    for lib,names in imports.items():
        path='/usr/lib/'+lib+'.dylib' if lib.startswith('lib') else '/System/Library/Frameworks/'+lib+'.framework/'+lib
        file=tmp/(lib+'.tbd')
        file.write_text(f"""--- !tapi-tbd
tbd-version: 4
targets: [ arm64-ios ]
install-name: '{path}'
exports:
  - targets: [ arm64-ios ]
    symbols: {names}
...
""")
        links.append(file)
    run('ld64.lld','-arch','arm64','-platform_version','ios','16.0','17.0','-adhoc_codesign','-o',app/'Pomeveil',obj,*links)
    run('llvm-objdump','--macho','--dylibs-used',app/'Pomeveil')
    for scale in [2,3]:
        run('rsvg-convert','--background-color=#1d1327','-w',str(60*scale),'-h',str(60*scale),'-o',app/f'Icon60@{scale}x.png',root/'assets/pomeveil.svg')
    info=dict(CFBundleIdentifier='io.pomeveil.aria.mic',CFBundleExecutable='Pomeveil',CFBundleName='Pomeveil',CFBundleDisplayName='Pomeveil',
        CFBundleDevelopmentRegion='en',CFBundleShortVersionString='2.1',CFBundleVersion='4',CFBundlePackageType='APPL',
        CFBundleInfoDictionaryVersion='6.0',CFBundleSupportedPlatforms=['iPhoneOS'],DTPlatformName='iphoneos',
        CFBundleIcons=dict(CFBundlePrimaryIcon=dict(CFBundleIconFiles=['Icon60'])),MinimumOSVersion='16.0',
        UIDeviceFamily=[1],LSRequiresIPhoneOS=True,UIRequiredDeviceCapabilities=['arm64'],UILaunchScreen={},
        UISupportedInterfaceOrientations=['UIInterfaceOrientationPortrait'],
        NSAppTransportSecurity=dict(NSAllowsLocalNetworking=True),
        NSPhotoLibraryUsageDescription='Choose a private picture for the glass backdrop.',
        NSCameraUsageDescription='Scan a Pomeveil sharing or Aria microphone QR code.',
        NSMicrophoneUsageDescription='Send live microphone audio to your paired laptop when you tap Start.',
        NSLocalNetworkUsageDescription='Connect to Pomeveil on the same Wi-Fi network.')
    (app/'Info.plist').write_bytes(plistlib.dumps(info))
    with zipfile.ZipFile(out/'Pomeveil.ipa','w',zipfile.ZIP_DEFLATED) as z:
        for file in sorted(app.iterdir()):z.write(file,file.relative_to(tmp))
