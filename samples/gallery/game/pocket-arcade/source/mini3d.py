"""Rebuild the tiny low-poly meshes with Python 3, no asset downloads."""
from pathlib import Path
import math
import struct

game = Path(__file__).resolve().parents[2]
# Two Views uses these meshes too.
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
for i in range(16):
    for a,b,c in [(0,1,2),(1,2,3)]:
        tri(*[edge(i+j//2,.0,.18,.0,1.22+j%2*.11,16) for j in (a,b,c)],"fff79b")
save("pulse")
box(0,.1,0,.93,.66,.79,"a13eca")
box(0,.76,0,.65,.13,.56,"d45dff")
for side in (-1,1):
    box(.2*side,.36,.39,.11,.2,.04,"fff9b1")
    box(.29*side,0,.16,.3,.22,.52,"672875")
    peak(.3*side,.8,0,.13,.29,"ff9765")
save("slime")
box(0,.19,0,.1,.63,.12,"ffc52d")
box(.09,.23,0,.24,.12,.11,"ffdf55")
for side in (-1,1):
    box(.17*side,.77,0,.12,.35,.12,"ffdc38")
    box(0,.9+.16*side,0,.36,.1,.12,"fff881")
save("key")

# Stepping stones
for i,(x,z) in enumerate([(-1.5,3),(-1.5,0),(1.5,0),(1.5,-3)]):
    y = .6*i
    box(x,y-1.4,z,1.62,.53,1.62,"694566")
    box(x,y-.92,z,2.26,.83,2.26,"aa5c59")
    box(x,y-.33,z,2.4,.33,2.4,"7ed553")
    box(x,y-.04,z,2.07,.05,2.07,"afe660")
    for side in (-1,1):
        box(x+side*.94,y,z+.99,.12,.1,.14,"ffeb84")
    if i==3:
        box(x+.77,y,z-.74,.07,1.86,.07,"4e3857")
        box(x+.39,y+1.3,z-.74,.76,.54,.07,"ff3949")
        box(x+.39,y+1.49,z-.74,.21,.18,.08,"fff2bb")
for x,z in [(-5,2),(5,-1),(-4,-6),(2,-10),(8,-9),(-9,-4)]:
    peak(x,-8,z,2.8,8.4,"6290c8")
    peak(x,-2,z,.8,2.45,"f2fcff")
for x,z in [(-4,-3),(5,4),(0,-8),(-8,1),(9,-4)]:
    box(x,-2,z,4,.42,1.32,"d7ebff")
    box(x,-1.7,z,2,.56,1,"fffdfa")
save("isles")

# Sunset checkpoint sprint
box(0,-.4,-20,90,.32,110,"6aba7a")
box(0,-.08,-20,8,.08,70,"474863")
for i in range(-5,28):
    box(0,0,-2*i,.1,.014,1,"fff2c9")
    for side in (-1,1):
        box(4*side,0,-2*i,.43,.06,2,["ef4e42","fff2cb"][i%2])
        if i%2==0:
            pine((5.7+i%3)*side,-.08,-2*i,1.25+i%3*.3)
for i in range(-5,6):
    peak(i*8,-.1,-52,10,10+i%3*3,"926398")
for x,z,col in [(-2,-10,"ffbb24"),(2,-20,"26e0dd"),(0,-30,"ff6483")]:
    arch(x,0,z,1.55,col)
    for i in range(-3,4):
        box(x+i*.41,.02,z,.4,.01,.44,col if i%2 else "fffade")
save("course")
box(0,.11,0,1,.27,1.73,"e22b44")
box(0,.38,-.03,.83,.3,.84,"203650")
box(0,.66,.03,.89,.08,.76,"ff5345")
box(0,.19,.88,1.04,.13,.12,"2b203b")
box(0,.53,.82,1.34,.09,.19,"ffbe38")
for side in (-1,1):
    for z in (-.5,.5):
        box(.53*side,0,z,.22,.41,.43,"211931")
    box(.39*side,.31,.86,.17,.13,.07,"ffdf54")
    box(.38*side,.35,.81,.08,.21,.09,"a91a40")
    box(.24*side,.556,-.19,.085,.2,1.34,"fff8c4")
save("car")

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
