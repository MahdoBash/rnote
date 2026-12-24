"""Generate a two-page search fixture with independent typed, ink and pixel content."""
import base64
import copy
import gzip
import json
from pathlib import Path

note = json.load(gzip.open("misc/file-tests/v0-15-0-test.rnote"))
snap = note["data"]["engine_snapshot"]
strokes, layers = snap["stroke_components"], snap["chrono_components"]
ink = next(i for i,v in enumerate(strokes) if "brushstroke" in (v["value"] or {}))
keys = [0, 8, 644]
snap["stroke_components"] = [strokes[i] for i in keys]
snap["chrono_components"] = [layers[i] for i in keys]
typed = strokes[8]["value"]["textstroke"]
typed["text"] = "Pulse and pulse"
typed["text_style"].update(font_size=38, ranged_text_attributes=[])
photo = strokes[644]["value"]["bitmapimage"]
photo["image"]["data"] = base64.b64encode(Path("oxygen.rgba").read_bytes()).decode()
photo["rectangle"]["affine"] = [1,0,0,1,360,1560]
lines = [
    [(0,0),(0,55)], [(30,0),(30,55)], [(0,27),(30,27)],
    [(78,0),(48,0),(48,55),(78,55)],[(48,27),(74,27)],
    [(95,0),(95,55),(124,55)],[(140,0),(140,55),(169,55)],
    [(201,0),(188,3),(182,15),(181,36),(186,50),(199,55),(211,52),(218,41),(218,14),(212,4),(201,0)]
]
for idx,line in enumerate(lines):
    item = copy.deepcopy(strokes[ink])
    def pt(x,y):
        return dict(pos=[x+65,y+340],pressure=0.75)
    brush = item['value']['brushstroke']
    brush['style']['smooth'].update(stroke_width=4,stroke_color=dict(r=0,g=0,b=0,a=1))
    brush['path'] = dict(start=pt(*line[0]),segments=[dict(lineto=dict(end=pt(*p))) for p in line[1:]])
    snap['stroke_components'].append(item)
    layer = copy.deepcopy(layers[ink])
    layer['value']['t'] = 100+idx
    snap['chrono_components'].append(layer)
snap["document"].update(x=0,y=0,width=793.701,height=2245.04)
snap["camera"].update(offset=[-80,-35],zoom=0.7)
Path("SearchTest.rnote").write_bytes(gzip.compress(json.dumps(note).encode()))

# A saved black sheet with a translucent highlight, a marker and solid ink.
snap["document"]["config"]["background"]["color"] = dict(r=0,g=0,b=0,a=1)
snap["stroke_components"] = [strokes[0]]
snap["chrono_components"] = [layers[0]]
for idx,(rgb,alpha,layer_name) in enumerate([
        ((1,0.92,0.05),0.5,"highlighter"),
        ((1,0,0),1,"highlighter"),
        ((0,1,0),1,{"user_layer":0})]):
    item = copy.deepcopy(strokes[ink])
    brush = item["value"]["brushstroke"]
    r,g,b = rgb
    brush["style"]["smooth"].update(stroke_width=30,stroke_color=dict(r=r,g=g,b=b,a=alpha))
    y = 280+idx*65
    brush["path"] = dict(start=pt(120,y-340),segments=[dict(lineto=dict(end=pt(500,y-340)))])
    snap["stroke_components"].append(item)
    layer = copy.deepcopy(layers[ink])
    layer["value"].update(layer=layer_name,t=100+idx)
    snap["chrono_components"].append(layer)
Path("BlackPaper.rnote").write_bytes(gzip.compress(json.dumps(note).encode()))
