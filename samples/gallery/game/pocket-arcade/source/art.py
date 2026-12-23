"""Generate the original low-resolution game art and sounds from primitives."""
import math, random, struct, wave, zlib
from pathlib import Path

assets = Path(__file__).resolve().parents[1] / "assets"
rng = random.Random(203)
r = rng.randrange
W,H = 1024,1408
pixels = bytearray(W*H*4)
ox=oy=0
night="202039"
cream="fff2bc"
gold="ffbc4a"

def rect(x,y,w,h,c):
    a,b=max(x+ox,x0),min(x+ox+w,x1)
    if a>=b: return
    data=(bytes.fromhex(c)+b"\xff")*(b-a)
    for row in range(max(y+oy,y0),min(y+oy+h,y1)):
        pixels[4*(row*W+a):4*(row*W+b)] = data

def oval(x,y,w,h,c):
    for j in range(-h,h+1):
        i=int(w*math.sqrt(1-(j/(h+.35))**2))
        rect(x-i,y+j,2*i+1,1,c)

def dot(x,y,c):
    rect(x-1,y,3,1,c)
    rect(x,y-1,1,3,c)

def cloud(x,y):
    for dy,c in [(3,"a598d9"),(1,"ffdfd5"),(0,"fff3dd")]:
        for dx,k in [(-14,5),(-6,9),(4,13),(15,6)]:
            oval(x+dx,y+dy-k//2,k,k//2,c)

def sky():
    for i,c in enumerate(["454885","5267b6","648fd5","73bfea","a4dcf4","ffe4ba"]):
        rect(-128,-112+44*i,512,44,c)
    oval(169,56,24,24,"ffe092")
    oval(169,56,21,21,"fff5c6")
    for _ in range(21): cloud(r(-128,385),r(15,120))
    for j,c in enumerate(["8da0c4","7563a5","483e77"]):
        for x in range(-128,384,2):
            y=int(123+32*j+15*math.cos(x*.047+j)+9*math.sin(x*.12))
            rect(x,y,2,340-y,c)
    for _ in range(20): cloud(r(-128,385),r(205,300))

def tree(x,y):
    oval(x,y+1,15,5,"235249")
    rect(x-4,y-21,9,22,"3d2b40")
    rect(x-2,y-18,4,18,"aa5c41")
    rect(x-2,y-5,1,5,"df9052")
    for dx,dy in [(0,-27),(-7,-19),(8,-18),(0,-14)]:
        for cy,c,radius in [(0,"193348",11),(-2,"13534c",10),(-4,"238058",9),(-6,"62ad52",7),(-8,"afd858",4)]:
            oval(x+dx,y+dy+cy,radius,radius-2,c)
        for _ in range(4):
            rect(x+dx+r(-6,7),y+dy+r(-9,-1),3,2,"87c54e")

def grass():
    rect(-128,-112,512,448,"79b958")
    for _ in range(3200):
        x,y=r(-128,384),r(-112,336)
        c=rng.choice(["599e50","91cc59","acd85e"])
        rect(x,y,r(2,7),1,c)
        rect(x+1,y-1,1,2,c)
    for _ in range(340):
        x,y=r(-128,384),r(-112,336)
        dot(x,y,rng.choice(["ffe693","ffc4ae","f8f6d6"]))
        rect(x,y,1,1,"df7248")

def forest(left,right,top,bottom):
    for y in range(-86,380,21):
        for x in range(-114,400,23):
            if x < left or x > right or y < top or y > bottom:
                tree(x+r(-4,5),y+r(-3,4))

def stone(x,y,w,h):
    rect(x,y,w,h,night)
    rect(x+1,y+1,w-2,h-3,"876689")
    rect(x+1,y+1,w-2,h-6,"b5989c")
    rect(x+1,y+1,w-3,2,"efd3aa")

def path(x,y,w,h):
    rect(x,y,w,h,"e7b876")
    for _ in range(w*h//40):
        rect(x+r(w),y+r(h),r(1,4),2,rng.choice(["f3d087","c38f5f"]))

def platform(x,y,w):
    for j in range(0,w,8):
        k=r(10,23)
        stone(x+j,y,9,k)
        rect(x+j,y+3,8,r(3,7),"226252")
    rect(x-1,y,w+2,4,"437e48")
    rect(x,y,w,2,"c8e86e")
    for _ in range(w//5): rect(x+r(w),y-2,1,2,"78bd4a")

def tower(x,y):
    stone(x-13,y-24,26,24)
    rect(x-6,y-12,12,12,night)
    for i in range(16):
        rect(x-i,y-40+i,1+i*2,1,["522f54","964559","d55a48","f48752"][i%4])
    rect(x-1,y-50,2,12,night)
    rect(x+1,y-49,10,6,"ffdd67")

for i in range(6):
    x0,y0 = i%2*512,i//2*448
    x1,y1=x0+512,y0+448
    ox,oy=x0+128,y0+112
    if i==0:
        sky()
        platform(0,170,72)
        platform(92,138,64)
        platform(176,106,80)
        tower(230,106)
    if i==1:
        grass()
        forest(26,235,44,224)
        for y in range(7):
            for x in range(9):
                a,b=20+24*x,28+24*y
                if x in (0,8) or y in (0,6) or (x==4 and y in (1,3,5)):
                    stone(a,b,24,24)
                else:
                    rect(a,b,24,24,["d6a86d","eaba79"][(x+y)%2])
                    rect(a+3,b+4,5,1,"f4cf94")
                if x==6 and y in (2,4):
                    oval(a+12,b+12,9,9,"88514b")
                    oval(a+12,b+12,7,7,gold)
                    dot(a+12,b+12,cream)
    if i==2:
        grass()
        path(25,69,208,22)
        path(25,141,208,22)
        path(40,80,18,72)
        path(198,80,18,72)
        for y in range(-110,336):
            x=121+int(4*math.sin(y*.13))
            rect(x-3,y,25,1,"ead082")
            rect(x,y,19,1,"459ecc")
            rect(x+r(16),y,4,1,"81dfdb")
        for y in (80,152):
            for x in range(109,147,5):
                rect(x,y-12,5,24,"7e4642")
                rect(x,y-11,4,22,"cb8451")
            tower(22,y+8)
            tower(234,y+8)
        forest(8,250,38,228)
        for x in range(63,214,27):
            if abs(x-127)>18: tree(x,137)
    if i==3:
        grass()
        for y in range(-4,229):
            for x in range(0,256):
                d = math.hypot(max(abs(x-128)-48,0),max(abs(y-112)-32,0))
                if 10 <= d <= 49:
                    c="35324b" if d < 13 or d>46 else ("f6dbc9" if (x+y)//7%2 else "e35453") if d<16 or d>43 else "57566a"
                    rect(x,y,1,1,c)
        for x in range(84,182,16):
            for y in [52,172]: rect(x,y,8,1,cream)
        for y in range(87,148,16):
            for x in [52,204]: rect(x,y,1,8,cream)
        for a in range(2):
            for b in range(8):rect(124+a*4,156+b*4,4,4,[night,cream][(a+b)%2])
        for x in [95,124,153]: tree(x,131)
        forest(19,238,17,253)
    if i==4:
        grass()
        for y in range(-110,336):
            x = 124 + int(7*math.sin(y*.077))
            rect(x-3,y,31,1,"f8d07e")
            rect(x-1,y,27,1,"3d799f")
            rect(x,y,25,1,"53b6cc")
            rect(x+r(19),y,6,1,"9ce5cd")
        path(28,103,82,25)
        path(156,103,56,25)
        for x in range(100,161,6):
            rect(x,99,6,33,"663b42")
            rect(x,101,5,29,"dd9255")
            rect(x+1,103,1,23,"f9c269")
        for y in (99,130):
            rect(100,y,62,3,"613848")
            rect(100,y,62,1,"ffce7f")
        tower(222,121)
        for x,y in [(38,82),(77,72),(195,72),(80,179),(53,168),(175,186),(209,173)]: tree(x,y)
        forest(18,237,36,225)
    if i==5:
        sky()
        for x in range(-118,388,38):
            y=r(140,218)
            platform(x,y,40)
            tree(x+20,y)
        tower(169,156)

x0,y0,x1,y1=0,1344,W,H
ox,oy=0,1344
# Palette-indexed fox, slime, cargo, banner and roadster.
palette={"k":night,"o":"fa863b","w":"fff0c7","s":"a13e47","r":"dc3c42","y":gold,"b":"428bbd","c":"8be7db","p":"9355b3","l":"dd85e4","g":"326e64"}
def sprite(n,rows):
    for j,row in enumerate(rows.split("/")):
        for i,ch in enumerate(row):
            if ch in palette:rect(16*n+i,j,1,1,palette[ch])
fox="..k.........k.../.kok.......kok../.kookkkkkkkook../.kooyyyyoooook../.kooooooooosok../.koookoookooosk./.kwookoookoowk../..kwwwkkwwwkk.../...kkwwwwkk...../..krrrrrrrrkk.../.korkbbbybkrsk../.kokkbbbbbk.kk../..kkkbbbbbkk..../"
sprite(0,fox+"...kookkkook..../...kssk.kssk..../...kkk..kkk.....")
sprite(1,fox+"....kookkokk..../....kssk.kk...../....kkk.........")
sprite(2,"................/.......ll......./......kplk....../....kkkkkkk...../...klllllllk..../..klwwlllllpk.../.klwlllllllppk../.klllkllllklpk../kplllkllllklppk./kplllkllllklppk./kpppllllllppppk./.kpppppppppppk../..kkkkkkkkkkk...")
sprite(3,"kkkkkkkkkkkkkkkk/kyyyyyyyyyyyyyyk/kyssssssssssssok/kyoyossssssoosok/kysoyossssoysook/kyosoyossoysosok/kysosoysoyossook/kyssosoyyosossok/kyosssoyyossosok/kyssosoysyosssok/kyossoysssyossok/kyssoysssssyosok/kysoysssssssyook/kyssssssssssssok/kooooooooooooook/kkkkkkkkkkkkkkkk")
sprite(4,"..kk............/.kyykkkkkkkkk.../.kyyrrrrrrrrsk../..kkrrrrrrrsk.../..kkrrrrrrrrsk../..kkssssssssssk./..kkkkkkkkkkkkk./..kk............/..kk............/..kk............/..kk............/..kk............/..kk............/..kk............/.kyyk.........../kkkkkk..........")
sprite(5,".......k......../......kyk......./.....kywyk....../....kywwwyk...../...kywwwwwyk..../....kywwwyk...../.....kywyk....../......kyk......./......kyk......./......kykkk...../......kyyyk...../......kykkk...../......kyyyk...../.......kkk......")
for i in range(16):
    a=i*math.pi/8
    for y in range(-8,8):
        for x in range(-8,8):
            u,v=round(x*math.cos(a)+y*math.sin(a)),round(-x*math.sin(a)+y*math.cos(a))
            if abs(u)>7 or abs(v)>4:continue
            c=night if abs(v)==4 or abs(u)==7 else "fc5546"
            if abs(v)<3 and -3<=u<=2:c="263259" if u<1 else "97e8ef"
            if abs(v)==2 and u==6:c=cream
            if abs(v)<=1 and 3<=u<=6:c=gold
            rect(104+i*16+x,y+8,1,1,c)
for x in range(16):
    for y in range(16):
        if 5<math.hypot(x-7.5,y-7.5)<7:rect(352+x,y,1,1,cream)
oval(376,13,7,2,"3a5644")
for n in range(2):
    for i in range(3):
        x=384+16*n+4*i
        rect(x,4,4,9,night)
        rect(x+1,5,3,5,"66dbf0" if not n else "f86e56")
        rect(x+1,5,2,2,cream)

def chunk(tag,data):
    return struct.pack(">I",len(data))+tag+data+struct.pack(">I",zlib.crc32(tag+data))
# Each scene owns one texture. Keep consistent icon positions but include only
# the sprites used in that scene. The menu requires no icon row at all.
sheets = [("jump", [0, 1]), ("push", [0, 3]), ("command", [4, 22, 24, 25]),
          ("drive", [4, *range(6, 22)]), ("quest", [0, 1, 2, 5, 22, 23]), ("atlas", [])]
for page, (name, icons) in enumerate(sheets):
    rows = bytearray()
    for row in range(448):
        start = 4 * ((page // 2 * 448 + row) * W + page % 2 * 512)
        rows.extend(b"\0" + pixels[start:start + 512*4])
    if icons:
        for row in range(16):
            line = bytearray(512 * 4)
            for icon in icons:
                x = 64 * icon
                start = 4 * (1344 + row) * W + x
                line[x:x+64] = pixels[start:start+64]
            rows.extend(b"\0" + line)
    header = struct.pack(">IIBBBBB", 512, 464 if icons else 448, 8, 6, 0, 0, 0)
    (assets / "textures" / (name + ".png")).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
        chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))

for name,tones in [("pop",[580,880]),("clear",[440,554,659,880,1108])]:
    with wave.open(str(assets/"audio"/(name+".wav")),"wb") as f:
        f.setparams((1,2,22050,0,"NONE","NONE"))
        for hz in tones:
            f.writeframes(b"".join(struct.pack("<h",int((1 if math.sin(i*hz*math.tau/22050)>0 else -1)*3300*(1-i/2000))) for i in range(2000)))

# Faceted crystals for the first-person stage, in the engine's linear RGB format.
for name,tint in [("left",(1,.1,.16)),("middle",(1,.58,.04)),("right",(.04,.96,.72))]:
    mesh=bytearray(b"RGM1")
    for n in range(8):
        def edge(j):
            angle = j*math.pi/4
            return (.31*math.cos(angle),.05,.22*math.sin(angle))
        for y,factor in [(.34,1),(-.34,.65)]:
            color = [min(1,(v+.07)*factor*(.7+n%4*.23)) for v in tint]
            for point in (edge(n),edge(n+1),(0,y,0)):
                mesh.extend(struct.pack("<6f",*point,*color))
    (assets/"models"/(name+".rgm")).write_bytes(mesh)
