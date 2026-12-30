"""Draw the original app icon and the two mode illustrations at high resolution."""
from pathlib import Path
from io import BytesIO
from struct import pack
from math import pi, sin, cos
from PIL import Image, ImageDraw, ImageFilter, ImageOps

OUT = Path(__file__).parent
S = 6

def xy(*values):
    return tuple(round(v * S) for v in values)

def canvas(w, h):
    return Image.new('RGBA', xy(w, h))

def gradient(size, start, end, slope=0):
    ramp = Image.linear_gradient("L").resize(size)
    if slope:
        other = Image.linear_gradient("L").transpose(Image.Transpose.ROTATE_90).resize(size)
        ramp = Image.blend(ramp, other, slope)
    return ImageOps.colorize(ramp, start, end).convert('RGBA')

def box(img, rect, radius, color):
    if isinstance(color, tuple):
        x,y,a,b = xy(*rect)
        fill = gradient((a-x+1,b-y+1), *color)
        mask = Image.new('L', fill.size)
        ImageDraw.Draw(mask).rounded_rectangle((0,0,a-x,b-y),S*radius,255)
        img.paste(fill, (x,y), mask)
    else:
        ImageDraw.Draw(img).rounded_rectangle(xy(*rect), radius*S, color)

def ellipse(im, rect, color):
    ImageDraw.Draw(im).ellipse(xy(*rect),color)

def dot(img, x, y, r, color):
    ellipse(img,(x-r,y-r,x+r,y+r),color)

def line(img, points, color, width):
    ImageDraw.Draw(img).line(xy(*points),color,round(width*S), joint="curve")
    for i in range(0,len(points),2):
        dot(img,points[i],points[i+1],width/2,color)

def poly(im, points, color):
    ImageDraw.Draw(im).polygon(xy(*points),color)

def place(bg, fg, cx, cy, angle=0, shadow=None):
    if angle:
        fg = fg.rotate(angle,Image.Resampling.BICUBIC,expand=True)
    x = round(S*cx - fg.width/2)
    y = round(S*cy - fg.height/2)
    if shadow:
        color, opacity, blur, dy = shadow
        stencil = Image.new('L',bg.size)
        stencil.paste(fg.getchannel('A'),(x,y+dy*S))
        shade = Image.new('RGBA',bg.size,color)
        shade.putalpha(stencil.filter(ImageFilter.GaussianBlur(blur*S)).point(lambda v:v*opacity))
        bg.alpha_composite(shade)
    bg.alpha_composite(fg,(x,y))

def logo():
    im = canvas(128,128)
    box(im,(2,2,126,126),30,('#489AFF','#2630C7',0.28))
    detail = canvas(128,128)
    line(detail,(27,46,97,46),'white',12)
    line(detail,(80,27,100,46,80,64),'white',12)
    line(detail,(101,82,31,82),'#72F3EB',12)
    line(detail,(48,64,28,82,48,101),'#72F3EB',12)
    place(im,detail,64,64,shadow=('#142279',0.3,3,3))
    im = im.resize((256,256),Image.Resampling.LANCZOS)
    # The older Windows resource compiler only understands DIBs in ICON
    # declarations. Supply the PNG-compressed icon group directly instead.
    sizes=(16,20,24,32,40,48,64,128,256)
    group=pack('<HHH',0,1,len(sizes))
    resources=bytearray()
    def resource(kind, key, payload):
        resources.extend(pack('<IIHHHHIHHII',len(payload),32,0xffff,kind,0xffff,key,0,0x1030,0x409,0,0))
        resources.extend(payload)
        resources.extend(bytes(-len(payload)%4))
    for index,size in enumerate(sizes,1):
        icon=im.resize((size,size),Image.Resampling.LANCZOS)
        if size >= 64:
            icon=icon.quantize(256)
        stream=BytesIO()
        icon.save(stream,format='PNG',optimize=True)
        data=stream.getvalue()
        resource(3, index, data)
        group+=pack('<BBBBHHIH',size%256,size%256,0,0,1,32,len(data),index)
    resource(14,101,group)
    (OUT/'icon-resources.bin').write_bytes(resources)
    im.save(OUT/'switch.ico',sizes=[(i,i) for i in sizes])
    return im

def sparkle(im,x,y,r,color):
    pts=[]
    for i in range(40):
        a=i*pi/20
        pts.extend([x+r*cos(a)**3,y+r*sin(a)**3])
    poly(im,pts,color)

def scene(blue):
    im=canvas(306,132)
    pal = ('#E1EBFF','#F1F6FF','#C1D6FC','#749DF5') if blue else ('#D7F5EC','#EBFBF6','#AAE3D3','#44BFA7')
    box(im,(0,0,306,160),15,(pal[0],pal[1],0.28))
    # Two dashed orbital paths and small focus marks.
    pen=ImageDraw.Draw(im)
    for i in range(0,340,5):
        pen.arc(xy(42,24,269,118),i,i+2.6,pal[2],S)
    for x,y in ((42,71),(254,99),(222,32)):
        dot(im,x,y,3.5,'white')
        dot(im,x,y,2,pal[3])
    for x,y,r,c in ((66,37,6,pal[3]),(55,101,4,'white'),(246,60,6.5,'white'),(233,103,4,pal[3]),(217,18,3,'white')):
        sparkle(im,x,y,r,c)
    for bx,by in [(18,84),(265,24)]:
        for dx in range(4):
            for dy in range(3):
                dot(im,bx+dx*7,by+dy*7,1,pal[2])
    return im

def cube(im,x,y,r,colors):
    top, left, right=colors
    layer=canvas(2*r+2,2*r+2)
    poly(layer,(1,r/2+1,1,1.5*r+1,r+1,2*r+1,r+1,r+1),left)
    poly(layer,(2*r+1,r/2+1,2*r+1,1.5*r+1,r+1,2*r+1,r+1,r+1),right)
    poly(layer,(1,r/2+1,r+1,1,2*r+1,r/2+1,r+1,r+1),top)
    line(layer,(1,r/2+1,r+1,r+1,2*r+1,r/2+1),'#EAFAFF',0.9)
    line(layer,(r+1,r+1,r+1,2*r+1),'#DCF6FF',0.6)
    place(im,layer,x,y,shadow=('#214AC2',0.25,3,3))

def terminal():
    im=scene(True)
    term=canvas(126,88)
    box(term,(1,2,125,87),11,('#96BDFF','#578AE7'))
    box(term,(1,0,125,84),11,('#FFFFFF','#EDF6FF'))
    box(term,(5,4,121,80),8,('#5C93FF','#1C3699',0.27))
    for x in [15,23,31]:
        dot(term,x,13,2.1,'#F0F8FF')
    line(term,(5,21,121,21),'#799FFF',0.85)
    line(term,(20,35,32,45,20,55),'white',4.2)
    line(term,(38,55,52,55),'#82F8FC',4)
    for x,l,c in [(19,23,'#779DFE'),(47,12,'#557FE1'),(65,17,'#557FE1')]:
        line(term,(x,68,x+l,68),c,2.4)
    place(im,term,140,64,6,('#315DCC',0.30,7,6))
    cube(im,180,95,20,('#91C8FF','#4487FE','#2452CA'))
    cube(im,221,95,20,('#C1CDFF','#8397FF','#4C61DE'))
    cube(im,200.5,64,20,('#B4F7FF','#57DCED','#12AECF'))
    return im

def gamepad():
    pad=canvas(86,54)
    for y,shade in [(4,'#90BBB9'),(2,'#D1E3E5'),(0,'#FFFFFF')]:
        box(pad,(8,4+y,78,37+y),15,shade)
        for side in [-1,1]:
            handle=canvas(34,49)
            box(handle,(2,0,32,48),15,shade)
            place(pad,handle,43+24*side,25+y,side*17)
    box(pad,(20,12,26,30),1.5,'#1C3553')
    box(pad,(14,18,32,24),1.5,'#1C3553')
    for x,y,c in [(63,15,'#FFAF47'),(57,21,'#42D6A4'),(69,21,'#FC7593'),(63,27,'#637FFF')]:
        dot(pad,x,y,2.7,c)
    for x in (38,48):
        line(pad,(x-1.5,30,x+1.5,30),'#AEBDC9',2.3)
    return pad

def android():
    im=scene(False)
    phone=canvas(68,114)
    box(phone,(2,1,66,113),12,('#4E9E95','#226966'))
    box(phone,(0,0,64,111),12,('#335674','#112E4C'))
    box(phone,(3.4,3.4,60.6,107.6),9,('#57EAC4','#03977F',0.23))
    box(phone,(24,6,40,9.5),1.7,'#213C56')
    for x1,x2 in [(15,21),(49,43)]:
        line(phone,(x1,26,x2,35),'white',2.3)
    ImageDraw.Draw(phone).pieslice(xy(10,31,54,73),180,360,'white')
    for x in (22,42):
        dot(phone,x,44,2.15,'#11A789')
    box(phone,(10,55,54,76),3,'white')
    line(phone,(25,103,39,103),'#C3FEEE',1.8)
    place(im,phone,144,65,-10,('#007961',0.29,6,5))
    place(im,gamepad(),193,91,-8,('#065456',0.28,5,5))
    return im

def save_banner(im,name):
    im = im.resize((612,264),Image.Resampling.LANCZOS)
    # Quantize the opaque artwork and composite the rounded corners against the card.
    bg = Image.new('RGB',im.size,'#FFFFFF')
    bg.paste(im,(0,0),im.getchannel('A'))
    bg.quantize(256,method=Image.Quantize.MEDIANCUT,dither=Image.Dither.NONE).save(OUT/name,optimize=True)

if __name__=='__main__':
    logo()
    save_banner(terminal(),'terminal.png')
    save_banner(android(),'android.png')
