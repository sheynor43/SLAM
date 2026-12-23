#!/usr/bin/env python3
"""Synthesizes SLAM's interface sounds (ADR-0254) into assets/sounds/*.ogg.

Everything is made here from oscillators and noise, no recordings. Every sound is layers of
the same few parts: a detuned supersaw through a closing filter, a laser (a distorted saw
falling in pitch), a snap of noise, a sub boom and a whoosh, in a small stereo room.

    python3 tools/ui-sounds/generate.py [output folder]

Needs numpy and ffmpeg (libvorbis). The noise is seeded: the same script gives the same
sound. The names are those of `MenuSound::name` in crates/slam-app/src/menu_sounds.rs.
"""
import pathlib, subprocess, sys
import numpy as np

R=48000;O=4;S=R*O; rng=np.random.default_rng(468)
def T(d): return np.arange(int(d*S))/S
def env(t,a,d,hold=0): return np.clip(t/a,0,1)*np.exp(-np.clip(t-a-hold,0,None)/d)
def saw(f,t=None,ph=0): p=(np.cumsum(f)/S+ph)%1; return 2*p-1
def filt(x,lo=None,hi=None,sl=2):
    X=np.fft.rfft(x,2*len(x)); f=np.fft.rfftfreq(2*len(x),1/S)+1e-9; g=np.ones_like(f)
    if lo: g/=np.sqrt(1+(lo/f)**(2*sl))
    if hi: g/=np.sqrt(1+(f/hi)**(2*sl))
    return np.fft.irfft(X*g)[:len(x)]
def sweep(x,cut,k=.35):  # state variable low-pass with a moving cutoff; band mixed in
    lo=b=0.; out=np.empty_like(x); g=np.tan(np.pi*np.minimum(cut/S,.45))
    a1=1/(1+g*(g+k)); xl=x.tolist(); gl=g.tolist(); al=a1.tolist(); o=[0.]*len(x)
    for i in range(len(xl)):
        v1=(b+gl[i]*(xl[i]-lo))*al[i]; v2=lo+gl[i]*v1; b=2*v1-b; lo=2*v2-lo; o[i]=v2+.5*v1
    return np.array(o)
def noise(n): return rng.standard_normal(n)*.5
def st(l,r=None): return np.stack([l,l if r is None else r],1)
def laser(d,f0,f1,tau,dec,drive=3,det=.012,sub=0.):
    t=T(d); f=f1+(f0-f1)*np.exp(-t/tau); ch=[]
    for s in(-1,1):
        x=saw(f*(1+s*det))+saw(f*(1-s*det*.6),ph=.37)+.6*np.sin(2*np.pi*np.cumsum(f*1.5)/S)
        x=filt(x*env(t,.0008,dec),90,9000); ch.append(np.tanh(drive*x*.5))
    y=st(*ch)
    if sub: y+=st(sub*np.sin(2*np.pi*np.cumsum(48+110*np.exp(-t/.02))/S)*env(t,.002,.09))
    return y
def snap(d,lo,hi,dec,w=1.):
    t=T(d); e=env(t,.0004,dec); c=noise(len(t)); return st(*[filt(((1-.5*w)*c+w*.7*noise(len(t)))*e,lo,hi) for _ in 'lr'])
def whoosh(d,a,b,c,pk=.3,res=.5):
    t=T(d); p=t/d; up=np.where(p<pk,.5-.5*np.cos(np.pi*p/pk),.5+.5*np.cos(np.pi*(p-pk)/(1-pk)))
    cut=np.where(p<pk,a*(b/a)**up,c*(b/c)**up); return st(*[sweep(noise(len(t)),cut,res)*up**1.3 for _ in 'lr'])
def supersaw(d,f,cut0,cut1,tau,dec,notes=(1,1.5,2),att=.001):
    t=T(d); ch=[]
    for s in range(2):
        x=sum(saw(np.full(len(t),f*n*(1+.011*(k-3)/3*(1+.1*s))),ph=rng.random()) for n in notes for k in range(7))/9
        ch.append(np.tanh(1.8*sweep(x,cut1+(cut0-cut1)*np.exp(-t/tau),.5)*env(t,att,dec)))
    return st(*ch)
def boom(d,f=46,dec=.25): t=T(d); x=np.sin(2*np.pi*np.cumsum(f+160*np.exp(-t/.018))/S)*env(t,.002,dec); return st(np.tanh(2.2*x))
def gate(y,hz,duty=.55,start=0):
    t=np.arange(len(y))/S; g=np.where(((t*hz)%1<duty)|(t<start),1.,.08); k=int(.0015*S); g=np.convolve(g,np.ones(k)/k,'same'); return y*g[:,None]
def crush(y,hz,bits): h=int(S/hz); i=(np.arange(len(y))//h)*h; q=2**bits; return np.round(y[i]*q)/q
def ring(y,f): t=np.arange(len(y))/S; return y*(np.sin(2*np.pi*f*t))[:,None]
def mix(d,*parts):
    y=np.zeros((int(d*S),2))
    for at,g,p in parts: i=int(at*S); n=min(len(p),len(y)-i); y[i:i+n]+=g*p[:n]
    return y
def room(y,sec,wet,hi=7000,lo=350,pre=.008):
    n=int(sec*S*1.2); t=np.arange(n)/S; out=np.zeros((len(y)+n+int(pre*S),2)); out[:len(y)]=y
    for c in range(2):
        ir=filt(rng.standard_normal(n)*np.exp(-6.9*t/sec),lo,hi); ir/=np.sqrt((ir**2).sum()); N=len(y)+n
        w=np.fft.irfft(np.fft.rfft(y[:,c],2*N)*np.fft.rfft(ir,2*N))[:N]; i=int(pre*S); out[i:i+N,c]+=wet*w
    return out
def done(y,peak,drive=1.4):
    y=np.stack([filt(y[:,c],32,15000) for c in(0,1)],1); y/=abs(y).max(); y=np.tanh(drive*y)
    n=len(y)//O*O; y=np.stack([filt(y[:,c],None,20000,6)[:n:O] for c in(0,1)],1)
    e=abs(y).max(1); last=np.nonzero(e>e.max()*.004)[0][-1]; y=y[:last+1]; k=min(len(y),480); y[-k:]*=np.linspace(1,0,k)[:,None]
    return y*peak/abs(y).max()

def pump(y,depth,rec):  # the boom ducks the synth, as a sidechain does
    t=np.arange(len(y))/S; return y*(1-depth*np.exp(-t/rec))[:,None]
def breath(d,pk,band,top=2200,pan=(0,0)):  # a soft rush of air: noise in a moving band
    n=int(d*R); p=np.arange(n)/n; a,b,c=band
    up=np.where(p<pk,.5-.5*np.cos(np.pi*p/pk),.5+.5*np.cos(np.pi*(p-pk)/(1-pk)))
    f=np.where(p<pk,a*(b/a)**up,c*(b/c)**up); swell=up**1.3
    def svf(x,f,k):
        g=np.tan(np.pi*np.minimum(f/R,.45)); bs=ls=0.; B=np.empty(n); L=np.empty(n)
        for i in range(n):
            v=(bs+g[i]*(x[i]-ls))/(1+g[i]*(g[i]+k)); w=ls+g[i]*v; bs=2*v-bs; ls=2*w-ls; B[i]=v; L[i]=w
        return B,L
    gust=np.clip(1+3*svf(rng.uniform(-1,1,n),np.full(n,14.),1.4)[1],.75,1.25)  # barely uneven
    q=(np.linspace(pan[0],pan[1],n)+1)*np.pi/4; out=np.empty((n,2)); common=rng.uniform(-1,1,n)
    for ch in(0,1):
        x=.6*common+.8*rng.uniform(-1,1,n); body=svf(x,f,1.3)[0]; veil=svf(x,f*1.2,1.8)[1]
        y=swell*gust*np.sqrt(900/f)*(np.cos(q) if ch==0 else np.sin(q))*(.6*body+.6*veil)
        for _ in range(2): y=svf(y,np.full(n,float(top)),1.414)[1]  # the hiss goes
        out[:,ch]=y
    return out
def plain(y,peak):  # no neon, no saturation: levelled, its end faded
    k=min(len(y)//4,1440); y[-k:]*=(.5+.5*np.cos(np.linspace(0,np.pi,k)))[:,None]; return y*peak/abs(y).max()
F=65.41
def kit(bright,sub,bite,duck,wet,drive):
    class K: pass
    k=K(); k.sub=sub; k.wet=wet; k.drive=drive
    def syn(d,m,c0,c1,tau,dec,notes=(1,1.5)):
        y=supersaw(d,F*m,c0*bright,c1*bright,tau,dec,notes); return pump(y,duck,.05) if duck else y
    k.syn=syn; k.las=lambda d,a,b,tau,dec,g=1.: g*bite*laser(d,a,b,tau,dec,3); k.snap=lambda d,lo,hi,dec,g=1.: g*snap(d,lo*bright,hi,dec)
    k.boom=lambda d,f,dec,g=1.: g*sub*boom(d,f,dec); k.air=lambda d,a,b,c,pk,g=1.: g*whoosh(d,a,b*bright,c,pk)
    k.out=lambda y,rs,w,p: done(room(y,rs,w*wet),p,drive); return k
s=kit(.85,1.15,.85,.25,.75,1.5); b=kit(.68,1.45,.75,.65,.85,1.8)
Q={}
Q['hover']=s.out(s.syn(.05,8,7000,2000,.01,.009,(1,)),.1,.22,.15)
Q['click']=s.out(mix(.2,(0,1,s.syn(.18,2,10000,450,.02,.038)),(0,1,s.snap(.07,1500,10000,.013)),(0,.9,s.boom(.15,58,.042)),(0,.9,s.las(.13,8200,200,.011,.028))),.24,.38,.54)
Q['click-soft']=s.out(mix(.14,(0,1,s.syn(.12,4,7000,500,.014,.024,(1,))),(0,.7,s.snap(.05,1800,9000,.009)),(0,.6,s.boom(.1,66,.024)),(0,.45,s.las(.08,5200,260,.009,.016))),.16,.3,.40)
Q['enter']=plain(breath(0.42,0.25,(220,1050,380)),.46)
Q['back']=plain(breath(0.34,0.2,(800,620,200),1700),.40)
Q['toggle-on']=s.out(mix(.22,(0,.7,s.syn(.07,4,5000,700,.01,.015,(1,))),(.058,1,s.syn(.15,6,11000,800,.018,.03)),(.058,.7,s.snap(.05,2800,12000,.01)),(.058,.8,s.las(.1,9000,650,.012,.02))),.24,.4,.46)
Q['toggle-off']=s.out(mix(.22,(0,.7,s.syn(.07,6,7000,900,.01,.015,(1,))),(.058,1,s.syn(.15,3,6500,350,.018,.032)),(.058,.6,s.snap(.05,1500,8000,.01)),(.058,.7,s.las(.1,4200,170,.013,.022))),.24,.38,.42)
Q['slider-step']=s.out(mix(.03,(0,1,s.syn(.025,8,7000,2500,.005,.005,(1,))),(0,.6,s.snap(.02,3000,11000,.003))),.06,.12,.18)
Q['type']=s.out(mix(.055,(0,1,s.syn(.045,2,3200,500,.009,.010,(1,))),(0,.8,s.snap(.03,900,6000,.005)),(0,.7,s.boom(.045,72,.011))),.06,.14,.34)
Q['erase']=s.out(mix(.06,(0,1,s.syn(.05,1.5,2300,350,.009,.011,(1,))),(0,.6,s.snap(.03,600,4000,.006)),(0,.8,s.boom(.05,60,.012))),.06,.14,.34)
Q['open']=plain(breath(0.35,0.26,(210,950,350)),.42)
Q['close']=plain(breath(0.28,0.22,(700,560,190),1600),.33)
Q['mods-open']=plain(breath(0.44,0.26,(180,1050,320)),.46)
Q['mods-close']=plain(breath(0.34,0.21,(750,580,180),1600),.35)
Q['mod-column']=plain(breath(0.09,0.35,(450,900,600)),.18)
Q['select-card']=s.out(mix(.15,(0,1,s.syn(.13,4,9000,600,.017,.027)),(0,.8,s.snap(.05,2400,12000,.008)),(0,.5,s.boom(.1,62,.024)),(0,.85,s.las(.1,6800,460,.012,.02))),.2,.36,.44)
Q['play']=b.out(mix(1.5,(0,1.15,b.boom(1.2,41,.34)),(0,1,b.syn(1.2,2,12000,330,.13,.30,(1,1.5,2,3))),(0,1,b.snap(.4,1300,11000,.065)),(0,.7,b.air(1.,9000,6500,280,.04)),(0,1.,b.las(.7,11000,105,.045,.16))),1.2,.55,.74)
Q['hold-tick']=s.out(mix(.07,(0,1,s.syn(.06,3,4500,700,.01,.013,(1,))),(0,.6,s.snap(.03,1800,8000,.005)),(0,.6,s.boom(.06,64,.014))),.1,.22,.32)
Q['hold-done']=b.out(mix(.75,(0,1.1,b.boom(.6,45,.17)),(0,1,b.syn(.55,2,10000,300,.07,.13,(1,1.5,2))),(0,1,b.snap(.15,1300,10000,.03)),(0,1.1,b.las(.45,10000,90,.04,.1))),.7,.5,.66)
Q['notify']=b.out(mix(.5,(0,.8,b.syn(.1,4,9000,1400,.02,.028)),(.10,1,b.syn(.3,4,13000,1400,.05,.075,(1.5,2))),(.10,.6,b.snap(.05,3200,12000,.012)),(.10,.4,b.las(.12,9000,900,.016,.025))),.48,.5,.46)
Q['warn']=b.out(mix(.45,*[(a,1,mix(.16,(0,1,b.syn(.15,3,9000,900,.03,.04,(1,1.06))),(0,.6,b.snap(.05,1800,9000,.01)),(0,.6,b.las(.12,5200,420,.016,.028)))) for a in(0,.14)]),.32,.38,.48)
Q['error']=b.out(mix(.6,(0,1,b.syn(.14,2,7000,500,.03,.045,(1,1.06))),(0,.7,b.las(.12,3800,150,.018,.03)),(.13,1.1,b.syn(.32,1.5,6500,260,.06,.09,(1,1.06))),(.13,1,b.boom(.3,46,.09)),(.13,.8,b.las(.25,3200,80,.03,.06))),.4,.4,.58)
Q['tally']=s.out(mix(.03,(0,1,s.syn(.025,12,9000,3000,.005,.005,(1,))),(0,.5,s.snap(.02,4000,12000,.003))),.07,.16,.16)
Q['rank']=b.out(mix(1.7,(0,1.2,b.boom(1.4,39,.4)),(0,1.1,b.syn(1.5,2,14000,420,.18,.40,(1,1.5,2,3,4))),(0,1.1,b.snap(.5,1100,12000,.09)),(0,.8,b.air(1.2,10000,7000,280,.03)),(0,.8,b.las(.8,12000,95,.05,.18))),1.4,.6,.78)
Q['expand']=plain(breath(0.18,0.32,(320,950,520)),.28)
Q['collapse']=plain(breath(0.16,0.26,(750,580,240),1700),.24)
Q['random']=b.out(mix(.75,*[(a,.55+.1*i,mix(.07,(0,1,b.syn(.06,m,9000,1500,.01,.014,(1,))),(0,.6,b.snap(.03,3000,12000,.005)),(0,.5,b.las(.05,7000,900,.008,.01)))) for i,(a,m) in enumerate([(0,8),(.045,6),(.1,9),(.17,6)])],(.27,1,b.boom(.3,52,.07)),(.27,1,b.syn(.35,4,12000,500,.04,.08,(1,1.5,2))),(.27,.9,b.snap(.08,1700,11000,.016)),(.27,.8,b.las(.2,9500,240,.02,.045))),.45,.45,.54)
Q['grab']=s.out(mix(.09,(0,1,s.syn(.08,4,2500,5500,.03,.02,(1,))),(0,.6,s.snap(.03,2500,10000,.006))),.12,.26,.28)
Q['drop']=s.out(mix(.14,(0,1,s.boom(.12,56,.034)),(0,.9,s.syn(.12,2,5500,350,.014,.026)),(0,.8,s.snap(.05,1200,8000,.01))),.18,.3,.42)
Q['shutter']=s.out(mix(.2,(0,.9,s.snap(.04,3500,13000,.006)),(0,.5,s.las(.05,9000,1800,.008,.01)),(.02,.8,s.air(.08,2500,9000,2500,.3)),(.085,1,s.snap(.06,1500,10000,.012)),(.085,.6,s.syn(.1,4,8000,900,.012,.02,(1,)))),.22,.34,.46)
Q['denied']=s.out(mix(.2,*[(a,1,mix(.08,(0,1,s.syn(.07,1.5,3200,400,.014,.018,(1,1.06))),(0,.8,s.boom(.07,58,.018)),(0,.4,s.snap(.03,900,5000,.007)))) for a in(0,.075)]),.12,.22,.42)
Q['logo']=b.out(mix(1.,(0,1,b.boom(.6,46,.16)),(0,1,b.syn(.9,1,11000,420,.09,.22,(1,1.5,2,3,4))),(0,.8,b.snap(.12,1500,10000,.022)),(0,.9,b.air(.75,500,9000,550,.3))),.9,.5,.62)
ris=gate(b.syn(.24,2,500,11000,.12,.4,(1,1.5,2)),28,.5); ris=ris*np.linspace(.3,1,len(ris))[:,None]
Q['menu-play']=b.out(mix(1.2,(0,.9,ris[:int(.2*S)]),(0,.5,b.air(.2,800,9000,9000,.98)),(.2,1.15,b.boom(.8,44,.23)),(.2,1,b.syn(.9,2,13000,480,.1,.22,(1,1.5,2,3))),(.2,1,b.snap(.2,1400,11000,.04))),1.,.52,.68)
names='hover click click-soft enter back toggle-on toggle-off slider-step type erase open close mods-open mods-close mod-column select-card play hold-tick hold-done notify warn error tally rank expand collapse random grab drop shutter denied logo menu-play'.split()
assert set(names) == set(Q)
out = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2] / 'assets/sounds'
out.mkdir(parents=True, exist_ok=True)
for name in names:
    pcm = (np.clip(Q[name], -1, 1) * 32767).astype('<i2').tobytes()
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 's16le', '-ar', str(R), '-ac', '2', '-i', '-',
                    '-map_metadata', '-1', '-fflags', '+bitexact', '-flags:a', '+bitexact',
                    '-c:a', 'libvorbis', '-q:a', '7', str(out / f'{name}.ogg')], input=pcm, check=True)
