"""Fit a Kokoro style mixture to fixed VoiceDesign speech. No network or microphone."""
import os
import subprocess as sp
import sys
from pathlib import Path

os.environ["OPENBLAS_NUM_THREADS"] = "1"
import numpy as np
from scipy.optimize import minimize
from scipy.fft import dct
from scipy.io.wavfile import write

sys.path.insert(0, str(Path(__file__).resolve().parent))
from voice_bank import ROOT, RUNTIME, TRAIN, TEST, profile, digest


def features(samples):
    x = samples[::2]
    frames = np.lib.stride_tricks.sliding_window_view(x, 480)[::120]
    rms = np.sqrt(np.mean(frames**2, axis=1))
    frames = frames[rms > np.quantile(rms, .65)*.35]
    power = abs(np.fft.rfft(frames * np.hanning(480), n=1024))**2
    edges = np.geomspace(7, 490, 28).astype(int)
    spectrum = np.stack([power[:,l:r].mean(axis=1) for l,r in zip(edges,edges[1:])],axis=1)
    coeff = dct(np.log(spectrum+1e-8), norm="ortho", axis=1)[:,1:14]
    corr = np.fft.irfft(power)
    corr /= np.maximum(corr[:,:1],1e-10)
    lag = np.argmax(corr[:,40:170],axis=1)+40
    pitch = 12000 / lag[corr[np.arange(len(lag)),lag]>.35]
    if len(pitch)<5:
        raise ValueError("Insufficient voiced samples")
    return np.r_[coeff.mean(0),coeff.std(0),np.log(np.quantile(pitch,[.25,.5,.75])), np.log(len(frames))]


def speak(line, sid, bank=None):
    env = dict(os.environ, POMEVEIL_SPEAKER=str(sid))
    if bank:
        env["POMEVEIL_VOICE_PROFILE"]=str(bank)
    data = sp.check_output(["./voice-hq"],input=(line+"\n").encode(),env=env,timeout=25)
    return np.frombuffer(data,dtype="<f4")


def main():
    os.umask(0o077)
    os.chdir(RUNTIME)
    key = profile()[0]
    work = ROOT/"target"/"voice-study"/key
    target = RUNTIME/"replies"/key
    original = np.memmap("kokoro-multi-lang-v1_0/voices.bin",mode="r",dtype="<f4").reshape(54,-1)
    def teacher(text):
        return np.fromfile(work/(digest(text)+".pcm"),dtype="<f4")
    def render(sid,text):
        f=work/f"{sid}-{digest(text)}.npy"
        if not f.exists():
            np.save(f,features(speak(text,sid)))
        return np.load(f)
    # Estimate a convex mixture from matched utterances, regularizing the
    # coefficients and emphasizing pitch and rhythm over individual phonemes.
    ids=list(range(11,20)) if "male " in profile()[1].lower().split("female")[0] else list(range(11))
    ids=sorted(set(ids+[3]))
    basis=[]
    for i in ids:
        basis.append([render(i,t) for t in TRAIN])
        print("Rendered",i,flush=True)
    basis=np.array(basis)
    ref=np.array([features(teacher(t)) for t in TRAIN])
    scale=np.maximum(basis.std(axis=0).mean(axis=0),.035)
    scale[-4:-1]/=2
    def loss(w):
        delta=(np.einsum("i,ijk->jk",w,basis)-ref)/scale
        return np.mean(delta**2)+.08*np.dot(w,w)
    res=minimize(loss,np.ones(len(ids))/len(ids),bounds=[(0,1)]*len(ids),
                 constraints={"type":"eq","fun":lambda w:w.sum()-1},method="SLSQP")
    if not res.success:
        raise RuntimeError(res.message)
    print("Weights",dict(zip(ids,res.x.round(3).tolist())))
    temp=target/"style.part"
    with temp.open("wb") as f:
        f.write((res.x @ original[ids]).astype("<f4").tobytes())
        f.truncate(original.nbytes)
    results=[]
    for i,text in enumerate(TEST):
        fixed=teacher(text)
        trial=speak(text,0,temp)
        baseline=speak(text,3)
        for label,x in (("original",fixed),("compact",trial),("baseline",baseline)):
            write(work/f"{label}-{i}.wav",24000,(np.clip(x,-1,1)*32767).astype("<i2"))
        results.append([np.mean(((features(x)-features(fixed))/scale)**2) for x in (baseline,trial)])
    average=np.sqrt(np.mean(results,axis=0))
    print("Held-out acoustic distance, stock and fitted",average,flush=True)
    if average[1]<average[0]:
        temp.replace(target/"style.bin")
    else:
        print("Profile not installed, no improvement.")

if __name__=="__main__":
    main()
