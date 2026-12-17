'use strict';
const $ = selector => document.querySelector(selector);
const menu = $('.menu');
function toggle(open) {
  menu.setAttribute('aria-expanded', String(open));
  $('#links').classList.toggle('open', open);
}
menu.onclick = () => toggle(menu.getAttribute('aria-expanded') !== 'true');
$('nav').addEventListener('click', e => { if (e.target.closest('a')) toggle(false); });
document.addEventListener('keydown', e => {
  if (e.key === 'Escape' && $('#links').classList.contains('open')) {
    toggle(false);
    menu.focus();
  }
});

for (let i = 0; i < 64; i++) {
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  const t = i / 63;
  path.setAttribute('d', 'M-20 '+(90+370*t)+' C190 '+(375-170*t-125*Math.sin(t*Math.PI))+' 380 '+(20+460*t)+' 720 320 S1210 '+(385-180*t+100*Math.sin(t*Math.PI))+' 1460 '+(70+350*t));
  $('#waves').append(path);
}

function switcher(container, select) {
  const buttons = document.querySelectorAll(container+' button');
  buttons.forEach(button => button.onclick = () => {
    buttons.forEach(b => b.setAttribute('aria-pressed', String(b === button)));
    select(button.dataset);
  });
}
switcher('.choices', ({image,alt}) => {
  const shot = $('.feature-image');
  shot.src = image;
  shot.alt = alt;
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches)
    shot.animate([{opacity:.3,transform:'translateY(6px)'},{opacity:1,transform:'none'}],{duration:300});
});

const repo = $('#repo');
const configured = document.querySelector('meta[name=pomeveil-repository]').content;
const host = location.hostname.match(/^([a-z0-9-]+)\.github\.io$/i);
const project = location.pathname.split('/')[1];
if (configured) repo.value = configured;
else if (host && project && project !== 'index.html') repo.value = 'https://github.com/'+host[1]+'/'+project;

let guide = 'desktop';
function step(title, description, command) {
  const h = document.createElement('h3');
  h.textContent = title;
  const p = document.createElement('p');
  p.textContent = description;
  $('#steps').append(h,p);
  if (!command) return;
  const pre = document.createElement('pre');
  const content = document.createElement('span');
  content.textContent = command;
  const copy = document.createElement('button');
  copy.setAttribute('aria-label','Copy commands for '+title);
  copy.setAttribute('aria-live','polite');
  copy.innerHTML = '<svg><use href="#copy"/></svg>';
  copy.onclick = async () => {
    try {
      await navigator.clipboard.writeText(command);
      copy.textContent = 'Copied';
    } catch {
      const selection = getSelection();
      selection.selectAllChildren(content);
      copy.textContent = 'Selected';
    }
    setTimeout(() => copy.innerHTML = '<svg><use href="#copy"/></svg>',2000);
  };
  pre.append(content,copy);
  $('#steps').append(pre);
}
function instructions() {
  const url = repo.value.trim().replace(/\/$/,'').replace(/\.git$/,'');
  const valid = /^https:\/\/github\.com\/[a-z0-9][a-z0-9-]*\/[a-z0-9_-][\w.-]*$/i.test(url);
  repo.setAttribute('aria-invalid',String(Boolean(url && !valid)));
  $('[data-repo]').href = valid ? url+'/tree/Development' : '#repository';
  $('#repo-note').textContent = valid ? 'Clone the Development branch once, then run the remaining commands in pomeveil.' :
    url ? 'Enter an HTTPS GitHub repository URL without a branch or query.' :
    'Paste the GitHub URL to generate a clone command, or start in a downloaded checkout.';
  $('#steps').replaceChildren();
  if (guide === 'extras') {
    step('Drive and screen mirroring','After installing the desktop app on x86-64 Linux, prepare rclone and UxPlay. You’ll need CMake, Ninja, bsdtar, OpenSSL, libplist and GStreamer development files. See the README for playback plugins and keyring requirements.', 'bash setup-desktop.sh');
    step('Aira voice assistant','Choose a local 4-bit model. Start with 0.6B for the smallest download, or substitute 1.7B or 4B. Setup requires Python 3.12+, CMake, Ninja and C/C++ compilers. Enable Aira in Settings after setup.', 'python3 setup-aira.py 0.6B');
    return;
  }
  step('1. Prepare your system','On Arch Linux, install the packages below. On other distributions, use their equivalents, including GTK development headers. Check that GTK is at least 4.20. If you already use rustup, omit rust and use the stable toolchain.',
    'sudo pacman -S --needed base-devel git rust cmake pkgconf gtk4 librsvg python python-pip curl bluez libimobiledevice usbmuxd\npkg-config --modversion gtk4');
  step('2. Get the source',valid ? 'Use an empty destination folder for the clone. Skip this step if you already have the source.' : 'Download and extract the project, then open a terminal in the folder containing Cargo.toml. You can also enter the repository URL above.',valid ? 'git clone --branch Development '+url+'.git\ncd '+url.split('/').pop() : null);
  if (guide === 'terminal') {
    step('3. Build and check devices','This builds the same executable. Headless commands run without a display or desktop session. GTK libraries are still required.', 'cargo build --release --locked\n./target/release/pomeveil --headless status');
    step('4. Watch for changes','Stream JSON readings until you press Ctrl+C. Bluetooth uses the system D-Bus and BlueZ.', './target/release/pomeveil --headless watch --source bluetooth --interval 5 --json');
  } else {
    step('3. Install and launch','Run as your normal user. The installer downloads dependencies and artwork, builds the release and adds a desktop entry. Keep the checkout for calendar sync and optional tools.', 'sh install.sh\n~/.local/bin/pomeveil');
    step('4. Connect a device','Use a USB data cable or pair your phone in Linux Bluetooth settings. Open My Devices → Live Connections and check the readings.', '~/.local/bin/pomeveil --status');
  }
}
repo.addEventListener('input',instructions);
$('[data-repo]').addEventListener('click',()=>{if ($('[data-repo]').hash) repo.focus();});
switcher('.guides', data => {guide = data.guide;instructions();});
instructions();
