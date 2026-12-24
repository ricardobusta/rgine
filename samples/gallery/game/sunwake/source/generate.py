"""Rebuild the original Sunwake triangle streams and synthesized chimes."""
from pathlib import Path
import math as m
import random
import struct
import wave

assets = Path(__file__).resolve().parents[1] / "assets"
rng = random.Random(124)
mesh = bytearray()
tau = m.tau


def color(hexcode):
    return tuple(((v / 255 + .055) / 1.055) ** 2.4 for v in bytes.fromhex(hexcode))


def tri(a, b, c, col):
    for point, tint in zip((a,b,c), [col]*3 if isinstance(col,str) else col):
        mesh.extend(struct.pack("<6f", *point, *color(tint)))


def quad(a,b,c,d,col):
    tri(a,b,c,col)
    tri(a,c,d,col)


def save(name):
    (assets / "models" / (name + ".rgm")).write_bytes(b"RGM1" + mesh)
    mesh.clear()


def box(x,y,z,w,h,d,top,front,side):
    a,b,c = x-w/2, y-h/2, z-d/2
    l,u,r = x+w/2, y+h/2, z+d/2
    quad((a,u,c),(l,u,c),(l,u,r),(a,u,r),top)
    quad((a,b,c),(l,b,c),(l,b,r),(a,b,r),side)
    for i in (c,r):
        quad((a,b,i),(l,b,i),(l,u,i),(a,u,i),front)
    for i in (a,l):
        quad((i,b,c),(i,b,r),(i,u,r),(i,u,c),side)


def ring(x,y,z,r,width,cols,n=64):
    def pt(i, distance):
        return (x+distance*m.cos(i*tau/n), y+distance*m.sin(i*tau/n), z)
    for i in range(n):
        quad(pt(i,r),pt(i+1,r),pt(i+1,r-width),pt(i,r-width),cols[i%len(cols)])


# Sky gradients, distant sun, ridgelines and glints on the water.
for i in range(24):
    def point(j,y):
        return (150*m.sin(j*tau/24),y,-150*m.cos(j*tau/24))
    levels = [(-155,"191733"),(-6,"815184"),(0,"ffc690"),(8,"ffab82"),
              (27,"e87186"),(68,"735188"),(150,"252855")]
    for (lo,lc),(hi,hc) in zip(levels,levels[1:]):
        a,b,c,d = point(i,lo),point(i+1,lo),point(i+1,hi),point(i,hi)
        tri(a,b,c,(lc,lc,hc))
        tri(a,c,d,(lc,hc,hc))
    tri(point(i,150),point(i+1,150),(0,150,0),"252855")
    tri(point(i,-155),point(i+1,-155),(0,-155,0),"191733")

ring(17,17,-95,11,11,["fff0b6"])
for i in range(76):
    x,y,z = rng.uniform(-95,95), rng.uniform(2,38), -89
    w = rng.uniform(.8,10)
    tri((x-w,y,z),(x+w,y,z),(x+1,y+rng.uniform(.1,.65),z),"ffbc98" if y<18 else "ed879b")
for j,(z,c1,c2) in enumerate([(-80,"c17089","df8890"),(-63,"875687","ac6184"),(-44,"554677","704e80")]):
    for i in range(-22,23):
        x=i*4
        peak=(x,rng.uniform(3,10)+min(12,abs(x)*.21)-j*2,z)
        tri((x-11,-3,z),peak,(x+11,-3,z),c1)
        tri((x-11,-3,z),peak,(x-3,-3,z),c2)
quad((-100,-2,-100),(100,-2,-100),(100,-2,100),(-100,-2,100),"534570")
for _ in range(180):
    z=rng.uniform(-38,-6)
    x=rng.uniform(-34,34)
    w=rng.uniform(.25,2.1)
    tri((x-w,-1.98,z),(x+w,-1.98,z),(x,-1.98,z+.1),"ffc194" if abs(x+.17*z)<2 else "a4668a")
# The larger court uses the view without the terrace.
(assets / "models/horizon.rgm").write_bytes(b"RGM1" + mesh)
# Broad flagstones, inlaid rails and gold seam down the causeway.
rock=("766286","433957","302b4b")
brass=("ffe2a1","d79356","9c5551")
ink=("4a4669","252445","181d38")
box(0,-.66,-1,10,1.22,13,*ink)
for i in range(-5,5):
    for j in range(-7,5):
        box(i+.5,-.04,j+.5,.982,.08,.982,rng.choice(["5b5275","655879","5f5575","544f71"]),*rock[1:])
for k in [-1,1]:
    for x in [1.04,1.14,3.92]:
        box(k*x,.012,-1,.036,.02,12,*brass)
    for z in [-6,-2,2,5]:
        x=k*4.55
        for y,w,h,tint in [(.18,1,.36,ink),(.43,.85,.14,brass),(2.4,.63,3.8,ink),
                           (4.34,.77,.13,brass),(4.56,.87,.3,rock),(4.77,1.06,.09,brass)]:
            box(x,y,z,w,h,w,*tint)
        box(x,2.3,z+.32,.052,3.6,.01,*brass)
        box(x-k*.61,3.91,z,1.5,.06,.06,*brass)
        a=x-k*.47
        b=x-k*1.18
        quad((a,3.89,z),(b,3.89,z),(b,2.34,z),(a,2.08,z),"ae385c")
        tri((a,2.08,z),(b,2.34,z),(b,1.68,z),"802d56")
        ring((a+b)/2,3.08,z+.01,.18,.033,["ffd997"],4)
    box(k*4.7,.23,-1,.42,.46,12,*ink)
    box(k*4.7,.49,-1,.5,.07,12,*brass)
    for z in [-1, -5.6]:
        x = k*2 if z==-1 else k*1.7
        for y,w,h,tint in [(.07,1.25,.14,ink),(.19,1,.1,brass),(.53,.82,.6,rock),
                           (.88,1.04,.12,ink),(.97,1.07,.05,brass)]:
            box(x,y,z,w,h,w,*tint)
        box(x,.53,z+.415,.08,.54,.02,*brass)
for j in range(-5,4):
    x,z=0,j+.5
    quad((0,.02,z-.22),(.1,.02,z),(0,.02,z+.22),(-.1,.02,z),"ebac72")
# The brass orrery.
ring(0,1.9,-5.9,1.83,.20,["d09062","e2a46b","fcc680","a45856"])
ring(0,1.9,-5.87,1.52,.043,["fff3ac"])
ring(0,1.9,-5.85,2.04,.024,["fbca8e"])
for i in range(24):
    a=i*tau/24
    x,y=2.04*m.cos(a),1.9+2.04*m.sin(a)
    ring(x,y,-5.81,.135 if i%3==0 else .05,.14 if i%3==0 else .05,["ffecaa"],4)
for y,w,h,tint in [(.14,1.8,.28,ink),(.62,1.18,.72,rock),(1.04,1.34,.12,brass)]:
    box(0,y,-5.6,w,h,w,*tint)
save("terrace")

for name,palette in [("dawn",["ff9c59","ffe39b","fff9d1","ff7851","db4562","ffb947"]),
                     ("tide",["4bc9ce","a9ffee","e7ffff","51e1eb","32749c","3697bf"]),
                     ("lens",["5b345e","ee9a69","b75a6c","612f54","332342","b35f6d"])]:
    for i,col in enumerate(palette):
        def pt(n):
            return (.30*m.cos(n*tau/6),.03,.30*m.sin(n*tau/6))
        tri(pt(i),pt(i+1),(0,.52,0),col)
        tri(pt(i),pt(i+1),(0,-.39,0),palette[(i+1)%6])
    ring(0,.06,-.06,.55,.012,["ffe3a8"],32)
    save(name)
ring(0,1.9,-5.7,1.35,1.35,["fff2b5"])
ring(0,1.9,-5.65,1.19,.016,["ffb46e"])
save("sun")

for name,notes in [("chime",[523.25,784,1046.5]), ("awaken",[392,523.25,659.25,784,1046.5,1568])]:
    frames=bytearray()
    for i in range(44100):
        sample=0
        for n,f in enumerate(notes):
            t=i/22050 - n*.11
            if t>0:
                sample += m.sin(t*tau*f)*min(1,t*120)*m.exp(-4*t)
        frames.extend(struct.pack("<h",int(8100*sample)))
    with wave.open(str(assets / "audio" / (name + ".wav")),"wb") as audio:
        audio.setparams((1,2,22050,0,"NONE","NONE"))
        audio.writeframes(frames)
