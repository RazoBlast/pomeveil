from pathlib import Path
import json,re,base64,os
def bundle():
    here=Path(__file__).resolve().parent
    glass=here.parent/'src/glass'
    sources=[(glass/(name+'.frag')).read_text() for name in ['scene','blur','copy','lens']]
    palette={}
    for name,dark,colors in re.findall(r'\(("?\w+"?), (false|true)\) => \[([0-9a-fx, ]+)\]',(glass/'mod.rs').read_text()):
        key='blue' if name=='_' else name.strip('"')
        palette.setdefault(key,[None,None])[dark=='true']=[int(v,16) for v in colors.split(',')]
    assert len(palette)==6 and all(all(v) for v in palette.values())
    prefs=Path(os.getenv('XDG_DATA_HOME',Path.home()/'.local/share'))/'pomeveil'
    appearance={}
    allowed={'accent':set(palette),'theme':{'light','dark'},'motion':{'reduced','full'},'splash':{'on','off'},'percentage':{'on','off'}}
    for k,values in allowed.items():
        f=prefs/k
        if f.exists() and (v:=f.read_text().strip()) in values:appearance[k]=v
    if (prefs/'glass').exists():
        for line in (prefs/'glass').read_text().splitlines():
            key,_,v=line.partition(' ')
            if key in ['blur','saturation','refraction','specular','tint'] and re.fullmatch(r'[0-9.]+',v):appearance[key]=v
            if key=='reduce' and v in ['on','off']:appearance[key]=v
            if key=='backdrop' and v in ['ribbons','fluted','calm']:appearance[key]=v
    data='const desktop='+json.dumps(appearance)+';const palettes='+json.dumps(palette)+',fragments='+json.dumps(sources)+';'
    html=(here/'index.html').read_text().replace('/*SOURCES*/',data+'\n'+(here/'glass.js').read_text()+'\n'+(here/'phone.js').read_text())
    for img in ['pomeveil.svg','devices.png']:
        payload=base64.b64encode((here.parent/'assets'/img).read_bytes()).decode()
        html=html.replace('asset:'+img,'data:image/'+('svg+xml' if img.endswith('svg') else 'png')+';base64,'+payload)
    return html
if __name__=='__main__':
    print(bundle())
