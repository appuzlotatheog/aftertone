#!/usr/bin/env python3
"""Create our original synthetic listening and verification recordings."""
from array import array
from math import exp, pi, sin, sqrt
from pathlib import Path
from random import Random
from subprocess import run
from tempfile import TemporaryDirectory
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent / "audio"
ROOT.mkdir(exist_ok=True)
RECORDS = [
    ("atlas", "Atlas", "Field Notes", "The Meridian", (146, 83, 68), (236, 165, 107)),
    ("pale-current", "Pale Current", "Pale Current", "Kite Season", (49, 91, 101), (129, 203, 211)),
    ("violet-hour", "Violet Hour", "Violet Hour", "North Glass", (67, 50, 100), (184, 150, 203)),
    ("green-room", "Green Room", "After Hours", "Marsh Signal", (45, 81, 68), (168, 179, 115)),
    ("motion-study", "Motion Study", "Motion Study", "The Meridian", (125, 57, 56), (251, 125, 92)),
    ("soft-focus", "Soft Focus", "Half Light", "North Glass", (48, 54, 79), (164, 172, 208)),
]

def ffmpeg(*args):
    run(["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y", *map(str, args)], check=True)

def cover(destination, index, base, light):
    rng = Random(index + 18)
    art = Image.new("RGB", (720, 720))
    pixels = art.load()
    x0, y0 = rng.choice([157, 257, 490, 540]), rng.choice([190, 230, 320, 415])
    for y in range(720):
        for x in range(720):
            dist = sqrt(((x-x0)*0.87)**2 + ((y-y0)*1.15)**2)
            glow = max(0, 1-dist/600)*0.66
            wave = (sin(y / 100 + sin(x / 160)) + 1) * 0.09
            noise = rng.gauss(0, 3)
            pixels[x,y] = tuple(int(max(0, min(255, dark*(0.58+wave) + bright*(glow+wave/3) + noise))) for dark, bright in zip(base,light))
    overlay = Image.new("RGBA", art.size)
    brush = ImageDraw.Draw(overlay)
    radius = 110 + index*12
    brush.ellipse((x0-radius,y0-radius,x0+radius,y0+radius),fill=(*light,161),outline=(*light,220),width=3)
    for band in range(8):
        baseline=455+band*24
        coords=[(x,baseline+58*sin((x+index*91+band*30)/215)+30*sin((x-band*27)/94)) for x in range(-10,741,4)]
        brush.polygon(coords+[(740,740),(-10,740)],fill=(*tuple(int(c*(.4+.09*band)) for c in base),236))
        brush.line(coords,fill=(*light,90-band*8),width=2)
    art = Image.alpha_composite(art.convert("RGBA"),overlay.filter(ImageFilter.GaussianBlur(.6))).convert("RGB")
    art.save(destination, quality=90)

def master(path, index, seconds, rate):
    rng=Random(732+index)
    base=82.407 * 2**(index/8)
    data=array("f")
    last=0.0
    for sample in range(seconds*rate):
        t=sample/rate
        measure=int(t*1.5)
        beat=t*1.5-measure
        pitch=base*[1, 1.498, 1.189, 1.334, 1.682, .891, 1.26][measure%7]
        chirp=sin(2*pi*(pitch*t + 4*sin(t*4.5) + (2.0+index)*t*t))
        next_partial=sin(2*pi*(pitch*2.06*t+8*sin(t*2.7)))
        last=last*.8+rng.uniform(-1,1)*.2
        transient=exp(-beat*8) * (last*.35 + .45*sin(2*pi*(42*t + 5*sin(beat*4))))
        gate=min(1,t*16,(seconds-t)*10)
        for spread in (1, -1):
            data.append(gate*(.23*chirp+.10*next_partial+.16*transient+.05*sin(2*pi*(410+spread*1.6)*t)))
    with open(path, "wb") as output:
        data.tofile(output)

with TemporaryDirectory() as scratch:
    work=Path(scratch)
    for index, (slug,title,album,artist,dark,light) in enumerate(RECORDS):
        rate=96000 if index==0 else 44100
        master_file=work/f"{slug}.f32"
        picture=work/f"{slug}.jpg"
        cover(picture,index,dark,light)
        master(master_file,index,18 if index==0 else 8,rate)
        raw=("-f","f32le","-ar",rate,"-ac","2","-i",master_file)
        tags=("-metadata",f"title={title}","-metadata",f"artist={artist}","-metadata",f"album={album}","-metadata","track=1")
        ffmpeg(*raw,"-i",picture,"-map","0:a","-map","1:v","-c:a","flac","-sample_fmt","s32" if index==0 else "s16",
               "-c:v","copy","-disposition:v","attached_pic",*tags,ROOT/f"{slug}.flac")
        if index==0:
            ffmpeg(*raw,"-i",picture,"-map","0:a","-map","1:v","-ar","48000","-c:a","libmp3lame","-b:a","160k","-c:v","copy","-disposition:v","attached_pic",*tags,ROOT/"atlas.mp3")
            ffmpeg(*raw,"-vn","-af","adelay=430:all=1","-c:a","flac",ROOT/"leading-silence.flac")
            ffmpeg(*raw,"-vn","-t","3.5","-c:a","flac",ROOT/"short-edit.flac")
            ffmpeg(*raw,"-vn","-ar","44100","-t","2","-c:a","pcm_s16le",ROOT/"sample.wav")
    master(work/"alternate.f32",9,18,48000)
    ffmpeg("-f","f32le","-ar","48000","-ac","2","-i",work/"alternate.f32","-c:a","flac",ROOT/"alternate.flac")
    (ROOT/"wrong-extension.mp3").write_bytes((ROOT/"pale-current.flac").read_bytes())
    (ROOT/"corrupted.flac").write_bytes(b"fLaC\x80\0\0\x22synthetic corruption")
    (ROOT/"interrupted.part").write_bytes((ROOT/"atlas.flac").read_bytes()[:8192])
    (ROOT/"atlas.lrc").write_text("[00:00.00] An instrumental recording\n[00:08.00] Original synthetic test fixture\n")
