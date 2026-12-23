"""Generate the valley meshes with Python's standard library. See build_materials.py for textures."""
from math import cos, sin, pi, sqrt, exp, hypot, tau
from pathlib import Path
from random import Random
import json
import struct
import wave

SAMPLE = Path(__file__).resolve().parents[1]
rng = Random(73)
rand = rng.uniform
GRASS, EARTH, ROCK, BARK, CROWN, LEAF = range(6)
SCENE = json.loads((SAMPLE / "scenes/meadow.json").read_text())
WATER = SCENE["water_reflection_y"]
OAKS = [e["position"] for e in SCENE["entities"] if e["components"].get("asset") == "oak"]


def scale(v, k):
    return tuple(x*k for x in v)


def add(a, b):
    return tuple(x+y for x, y in zip(a, b))


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return y*w-z*v, z*u-x*w, x*v-y*u


def unit(v):
    return scale(v, 1 / sqrt(sum(x*x for x in v)))


def mirror(t):
    return 1 - abs(t % 2 - 1)


def uv(tile, u, v):
    # Leave half a texel plus margin at the coarsest enabled mip level.
    return ((tile % 3 + .02 + .96*mirror(u))/3, (tile//3 + .02 + .96*mirror(v))/2)


class Mesh:
    def __init__(self):
        self.data = bytearray(b"RGM2")

    def vertex(self, p, color, tex):
        self.data.extend(struct.pack("<8f", *p, *color, *tex))

    def quad(self, points, color, tile, rect=(0, 0, 1, 1)):
        u, v, s, t = rect
        tex = [uv(tile, u, v), uv(tile, s, v), uv(tile, s, t), uv(tile, u, t)]
        for i in (0, 1, 2, 0, 2, 3):
            self.vertex(points[i], color, tex[i])

    def save(self, name):
        (SAMPLE / "assets/models" / (name + ".rgm")).write_bytes(self.data)


def branch(mesh, a, b, r, tip, sides=8):
    axis = unit(add(b, scale(a, -1)))
    side = unit(cross(axis, (0, 0, 1) if abs(axis[2]) < .95 else (1, 0, 0)))
    up = cross(axis, side)

    def ring(center, radius, i):
        angle = tau*i/sides
        return add(center, add(scale(side, radius*cos(angle)), scale(up, radius*sin(angle))))

    for i in range(sides):
        mesh.quad([ring(a, r, i), ring(a, r, i+1), ring(b, tip, i+1), ring(b, tip, i)],
                  (.62, .63, .63), BARK, (i/sides, 1, (i+1)/sides, 0))


def mass(mesh, center, size, tile, tint, sides=9, rows=5):
    """An irregular closed mass with a continuous texture around the equator."""
    phase = rand(0, tau)

    def point(i, j):
        a, b = tau*i/sides, pi*j/rows
        k = 1 + .14*sin(a*3 + phase + b)*sin(b) + .07*cos(5*a + 2*b)*sin(b)
        return add(center, (size[0]*cos(a)*sin(b)*k, size[1]*cos(b)*k, size[2]*sin(a)*sin(b)*k))

    for i in range(sides):
        for j in range(rows):
            shade = (.55 + .48*(1-j/rows)) if tile == CROWN else 1
            mesh.quad([point(i,j), point(i+1,j), point(i+1,j+1), point(i,j+1)],
                      scale(tint, shade), tile, (2*i/sides, j/rows, 2*(i+1)/sides, (j+1)/rows))


def oak():
    wood, crowns, leaves = Mesh(), Mesh(), Mesh()
    trunk = [(0,-.24,0), (.08,.43,.03), (-.12,1.43,.06), (.06,2.25,-.09), (.28,3.5,0)]
    for i, (a, b) in enumerate(zip(trunk, trunk[1:])):
        branch(wood, a, b, [.43,.27,.20,.13][i], [.27,.20,.13,.055][i], 14)
    for i in range(8):
        a = i*2.4
        branch(wood, trunk[1], (cos(a)*.89,-.08,sin(a)*.89), .145,.035)
    for i in range(15):
        a = 2.4*i
        reach = rand(1.3,2.15)*(1-i*.047)
        height = 2.35 + i*.165 + rand(-.3,.3)
        elbow = (cos(a)*reach*.65, height-.66, sin(a)*reach*.65)
        center = (cos(a)*reach, height, sin(a)*reach)
        branch(wood, trunk[2 if i < 7 else 3], elbow, .108,.055)
        branch(wood, elbow, center, .06,.018)
        size = (rand(.82,1.24),rand(.5,.85),rand(.83,1.23))
        mass(crowns, center, scale(size,.81), CROWN, (.39,.53,.48), 12, 6)
        for _ in range(135):
            angle, y = rand(0,tau), rand(-1,1)
            radial = sqrt(1-y*y)
            offset = (cos(angle)*radial*size[0], y*size[1], sin(angle)*radial*size[2])
            base = add(center, scale(offset, rand(.72,1.03)))
            direction = angle+rand(-1,1)
            side = scale((-sin(direction),rand(-.6,.6),cos(direction)),rand(.12,.21))
            tip = add(base,scale((cos(direction),rand(-1.6,1.3),sin(direction)),rand(.18,.35)))
            shade = rand(.67,1.48) * (1 + y*.36)
            leaves.quad([add(base,side),add(base,scale(side,-1)),add(tip,scale(side,-1)),add(tip,side)],
                        scale((1.38,1.52,1.18),shade), LEAF, (0,1,1,0))
    wood.save("oak")
    crowns.save("canopy")
    leaves.save("leaves")


def distance(x, z):
    return hypot((x-4.55)/4.45,(z+4.6)/4.6) + .035*sin(2*x+z) + .028*cos(3*z-x)


def trail(z):
    return -.35 - .53*cos(.49*z) + max(0., -z-5)*.56


def height(x, z):
    d = distance(x,z)
    bank = min(0., (d-1.04)*1.7)
    return max(-.95, bank) + .03*sin(x*2+z)*cos(z*1.6) + .016*sin(x*4-z*3)


def contact(x, z):
    # Local occlusion at roots. Directional shadows are evaluated by the renderer.
    factor = 1.
    for tx, _, tz in OAKS:
        dx, dz = x-tx, z-tz
        if dx*dx+dz*dz < 3:
            factor *= 1 - .8*exp(-2.8*(dx*dx+dz*dz))
    return factor


def ground():
    land, pond = Mesh(), Mesh()
    # The continuous bed intersects the water on all sides. The water mesh extends
    # into dry ground so the depth buffer cuts an organic edge at any wave phase.
    def ground_x(i, z):
        # The same boundary vertices belong to both sides of the trail.
        width = .082*sin(z*2.4) + .041*cos(z*7.4+i*.67)
        weight = max(0., 1.-max(0, abs(i)-4)/65)
        return i*.2 + weight*(min(2.9, trail(z)) + max(-1,min(1,i/4))*width)

    for iz in range(-90, 51):
        for ix in range(-90, 90):
            z = iz*.2
            mid = ground_x(ix+.5, z+.1)
            path = -4 <= ix < 4
            d = distance(mid,z+.1)
            tile = EARTH if path else GRASS
            if d < 1.045 and not path:
                tile = ROCK
            for i,j in ((0,0),(1,0),(1,1),(0,0),(1,1),(0,1)):
                pz = (iz+j)*.2
                px = ground_x(ix+i, pz)
                level = height(px,pz)
                shade = contact(px,pz) * (.84 + .14*cos(px*2+pz) + .06*sin(pz*4))
                tint = [(.57,.77,.61), (.97,.88,.79), (.48,.56,.54)][tile]
                land.vertex((px,level,pz),scale(tint,shade),uv(tile,(ix+i)/10,(iz+j)/10))
    for iz in range(-88, 7):
        for ix in range(-5, 82):
            if distance(ix*.12,iz*.12) > 1.18:
                continue
            for i,j in ((0,0),(1,0),(1,1),(0,0),(1,1),(0,1)):
                x,z = (ix+i)*.12, (iz+j)*.12
                shallow = min(1.,max(0.,(distance(x,z)-.63)*3.))
                pond.vertex((x,WATER,z),(.005+.064*shallow,.128+.28*shallow,.166+.18*shallow),(0,0))
    land.save("sanctuary")
    pond.save("water")


def meadow():
    mesh = Mesh()
    for _ in range(8100):
        x, z = rand(-11,12), rand(-13,6)
        d = distance(x,z)
        if d < 1.03 or abs(x-trail(z)) < rand(.64,1.03):
            continue
        y = height(x,z) - .025
        h = rand(.055,.24) * (2.7 if d < 1.14 else 1)
        brightness = contact(x,z)*rand(.8,1.42)
        for _ in range(4):
            a = rand(0,tau)
            dx,dz = cos(a),sin(a)
            w = rand(.008,.031)
            length = h*rand(.5,1.4)
            tip = (x+dx*length*.55, y+length, z+dz*length*.55)
            for p, v in [((x+dz*w,y,z-dx*w),.32),((x-dz*w,y,z+dx*w),.32),(tip,1.28)]:
                mesh.vertex(p,scale((.83,1.1,.69),v*brightness),uv(CROWN,.4,.43))
        if rng.random() < .09:
            stem = (x,y+h*1.25,z)
            mesh.vertex((x-.005,y,z),(.3,.6,.3),uv(CROWN,.1,.1))
            mesh.vertex((x+.005,y,z),(.3,.6,.3),uv(CROWN,.1,.1))
            mesh.vertex(stem,(1,1,1),uv(CROWN,.1,.1))
            color = rng.choice([(3.2,2.7,2.4),(3.9,1.6,.14),(2.5,.8,3.8)])
            for i in range(6):
                a = i*tau/6
                for p in (stem,add(stem,(cos(a)*.039,.015,sin(a)*.039)),
                          add(stem,(cos(a+.8)*.038,.018,sin(a+.8)*.038))):
                    mesh.vertex(p,color,uv(ROCK,.53,.49))
    mesh.save("flowers")


def scenery():
    mesh = Mesh()
    for layer in range(3):
        def ridge(i, j):
            x = i*.48
            z = -15 - layer*7 - j*.79 + .7*cos(.44*x)
            peak = 3 + layer*3 + 1.8*sin(x*.31+layer) + .74*sin(x*.72+layer*4) + .38*cos(x*1.5)
            y = -.8 + peak*sin(pi*j/16) + .24*cos(x*4+j*2)
            return x,y,z

        for i in range(-86,86):
            for j in range(16):
                mesh.quad([ridge(i,j),ridge(i+1,j),ridge(i+1,j+1),ridge(i,j+1)],
                          (.43,.56,.62), ROCK,(i/12,j/7,(i+1)/12,(j+1)/7))
    wet = Mesh()
    for i in range(150):
        a = rand(0,tau)
        x, z = 4.55+4.67*cos(a), -4.6+4.8*sin(a)
        if abs(x-trail(z)) < .93 or sin(4*a) < -.5:
            continue
        r = rand(.08,.59)
        mass(wet,(x,height(x,z)-.07,z),(r,.75*r,1.27*r),ROCK,(.68,.71,.64),8,4)
    # Distant tree line and understory. Keep the vista open above the far bank.
    for _ in range(142):
        x,z = rand(-17,17),rand(-17,9)
        if (abs(x) < 9.7 and -12 < z < 6) or (1 < x < 8 and -14 < z < -9):
            continue
        h = rand(1.6,4.9)
        branch(mesh,(x,-.3,z),(x,h*.77,z),h*.049,.09,6)
        tint = rng.choice([(.23,.46,.38),(.21,.38,.36),(.4,.56,.35)])
        for i in range(4):
            a = i*2.4 + x
            r = rand(.14,.27)*h
            mass(mesh,(x+cos(a)*h*.18,h*(.48+i*.14),z+sin(a)*h*.18),
                 (r,.93*r,r),CROWN,tint,8,4)
    for _ in range(86):
        x,z = rand(-9,10),rand(-12,5)
        if distance(x,z) < 1.13 or abs(x-trail(z)) < 1.7:
            continue
        r = rand(.18,.65)
        mass(mesh,(x,.21*r,z),(r,.68*r,r),CROWN,(.49,.69,.52),10,5)
    # A granite ledge projects into the pool behind the landing.
    for i in range(21):
        x = 2.2 + .33*i
        h = 1.21 + .22*sin(i*.7) + rand(-.17,.16)
        mass(wet,(x,.83,-10.23),(.97,h,1.07),ROCK,(.53,.64,.68),10,7)
    for side in (-1,1):
        for _ in range(12):
            mass(wet,(5.9+side*rand(.95,2.24),rand(.02,1.4),-9.24),
                 (rand(.4,.91),rand(.38,1.18),rand(.44,.97)),ROCK,(.63,.69,.71))
    mesh.save("cliffs")
    wet.save("shore")


def waterfall():
    falls = Mesh()
    for i in range(32):
        x = 5.12+i*.048
        speed = rand(.8,1.24)
        width = rand(.026,.048)
        top = rand(2.05,2.21)
        for j in range(20):
            for side,k in ((-1,0),(1,0),(1,1),(-1,0),(1,1),(-1,1)):
                t = (j+k)/20
                p = (x+side*width*(1+.48*t), top-(top+.24)*t*t, -9.62 + 1.45*speed*t)
                falls.vertex(p,scale((.17,.54,.63),speed),((i+(side+1)/2)/32,t))
    falls.save("cascade")

    # Seeded filtered noise gives the interaction a short rush of water.
    rate = 22050
    samples = bytearray()
    low = high = 0.
    for i in range(rate*5):
        noise = rand(-1,1)
        low += .028*(noise-low)
        high += .31*(noise-high)
        gain = min(1, i/(rate*.28), (rate*5-i)/(rate*.9))
        gain *= .84 + .09*sin(i*3/rate) + .07*sin(i*7/rate)
        samples.extend(struct.pack("<h",int((low*.64 + high*.24)*gain*26000)))
    with wave.open(str(SAMPLE / "assets/audio/falls.wav"), "wb") as out:
        out.setparams((1,2,rate,0,"NONE",""))
        out.writeframes(samples)


def deck():
    mesh = Mesh()
    # Cross the shallows from the west bank. Coordinates are relative to the marker.
    for i in range(18):
        x = -3.65 + i*.24
        branch(mesh,(x,.035,-.82),(x,.035,.82),.13,.13,8)
    for side in (-1,1):
        z = side*.79
        for i in (0,6,12,17):
            x = -3.65 + i*.24
            branch(mesh,(x,-1.,z),(x,.82,z),.077,.062)
        branch(mesh,(-3.65,.74,z),(.43,.74,z),.045,.045)
    mesh.save("lookout")


if __name__ == "__main__":
    oak()
    ground()
    meadow()
    scenery()
    waterfall()
    deck()
