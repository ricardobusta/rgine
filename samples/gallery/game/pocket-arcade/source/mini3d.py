"""Rebuild the tiny low-poly meshes with Python 3, no asset downloads."""
from pathlib import Path
import math
import struct

game = Path(__file__).resolve().parents[2]
# Two Views uses these two meshes.
shared = {"garden", "fox"}
mesh = bytearray(b"RGM1")


def save(name):
    folder = "shared" if name in shared else "pocket-arcade"
    (game / folder / "assets/models" / (name+".rgm")).write_bytes(mesh)
    del mesh[4:]


def tri(a, b, c, color, light=1):
    rgb = [light*(v/255)**2.2 for v in bytes.fromhex(color)]
    for point in (a, b, c):
        mesh.extend(struct.pack("<6f", *point, *rgb))


def box(x, y, z, w, h, d, color):
    # Bottom centre origin
    for axis, shade in enumerate([.61, 1, .79]):
        u, v = (axis+1)%3, (axis+2)%3
        for sign in [-1, 1]:
            corners = []
            for a, b in [(-1,-1), (1,-1), (1,1), (-1,1)]:
                p = [x,y+h/2,z]
                for i, t in [(axis,sign), (u,a), (v,b)]:
                    p[i] += t*[w,h,d][i]/2
                corners.append(p)
            for j in (1,2):
                tri(corners[0], corners[j], corners[j+1], color, shade)


def edge(i, x, y, z, r, sides):
    angle = i*math.tau/sides
    return (x+r*math.cos(angle), y, z+r*math.sin(angle))


def peak(x, y, z, r, h, color, sides=6):
    for i in range(sides):
        tri(edge(i,x,y,z,r,sides), edge(i+1,x,y,z,r,sides),
            (x,y+h,z), color, (1,.8,.57,.7)[i%4])


def pine(x, y, z, h=1):
    box(x,y,z,.19,h,.19,"853f42")
    for i, col in enumerate(["11635d","248164","53b96c"]):
        peak(x,y+h*(.4+i*.46),z,h*(.84-.16*i),h*1.1,col)


def arch(x,y,z,r,col):
    for side in (-1,1):
        box(x+r*side,y,z,.22,2.25,.3,"593859")
        box(x+r*side,y+.3,z,.24,1.6,.32,col)
        box(x+r*side,y,z,.4,.34,.5,"302849")
    box(x,y+2.15,z,2*r+.5,.35,.4,col)
    for i in range(-3,4):
        box(x+i*r/4,y+2.21,z+.201,.13,.21,.02,"fffce1")


# A little red fox with a scarf, white tail tip, and boots.
for side in (-1,1):
    box(.15*side,0,0,.21,.22,.29,"482844")
    box(.22*side,.86,0,.18,.21,.17,"662b39")
    box(.22*side,.88,-.03,.19,.11,.2,"ff9041")
    box(.16*side,.67,-.26,.08,.12,.06,"211834")
box(0,.12,0,.48,.46,.38,"ef6b27")
box(0,.53,0,.65,.37,.5,"ff9638")
box(0,.43,0,.59,.13,.46,"27d8eb")
box(0,.57,-.26,.26,.13,.15,"fffad0")
box(0,.19,.31,.26,.2,.39,"fa6732")
box(0,.27,.5,.24,.23,.18,"ffefbc")
save("fox")

peak(0,.01,0,.39,.001,"354855",12)
save("shade")

box(0,.19,0,.1,.63,.12,"ffc52d")
box(.09,.23,0,.24,.12,.11,"ffdf55")
for side in (-1,1):
    box(.17*side,.77,0,.12,.35,.12,"ffdc38")
    box(0,.9+.16*side,0,.36,.1,.12,"fff881")
save("key")

# Walled grove
box(0,-.6,0,30,.48,30,"286566")
box(0,-.45,0,9,.45,9,"4db77a")
for i in range(-4,5):
    for side in (-1,1):
        pine(side*(5+i%2),0,i*1.5,1+i%3*.3)
        pine(i*1.5,0,-5.5,1.5+i%3*.3)
        box(i,0,side*4.4,.98,.28,.25,"7d779d")
    for j in range(-4,5):
        if (i+j)%2==0:
            box(i,0,j,.96,.01,.96,"56be76")
        if (i*7+j*11)%6==1:
            box(i+.2,0,j,.11,.13,.14,"fff18a")
            box(i+.39,0,j-.1,.12,.17,.11,"ff9d77")
for i in range(4):
    box(2,.015,-i,.86,.01,.8,"c7c28a")
arch(2,0,-3.4,1,"ffd45a")
save("garden")
