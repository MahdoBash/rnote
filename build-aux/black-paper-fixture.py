import copy
import gzip
import json
from pathlib import Path

note = json.load(gzip.open("misc/file-tests/v0-15-0-test.rnote"))
snap = note["data"]["engine_snapshot"]
strokes, layers = snap["stroke_components"], snap["chrono_components"]
ink = next(i for i,v in enumerate(strokes) if "brushstroke" in (v["value"] or {}))
snap["document"].update(x=0,y=0,width=793.701,height=1122.52)
snap["camera"].update(offset=[-80,-35],zoom=0.7)

def pt(x, y):
    return dict(pos=[x,y],pressure=0.75)

# A saved black sheet with a translucent highlight, a marker and solid ink.
snap["document"]["config"]["background"].update(color=dict(r=0,g=0,b=0,a=1), pattern="none")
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
    brush["path"] = dict(start=pt(120,y),segments=[dict(lineto=dict(end=pt(500,y)))])
    snap["stroke_components"].append(item)
    layer = copy.deepcopy(layers[ink])
    layer["value"].update(layer=layer_name,t=100+idx)
    snap["chrono_components"].append(layer)
Path("BlackPaper.rnote").write_bytes(gzip.compress(json.dumps(note).encode()))

# Many distinct short strokes. Leave the bottom clear for a live pen pass.
snap["document"]["config"]["background"]["color"] = dict(r=1,g=1,b=1,a=1)
snap["stroke_components"] = [strokes[0]]
snap["chrono_components"] = [layers[0]]
for i in range(1200):
    item = copy.deepcopy(strokes[ink])
    brush = item["value"]["brushstroke"]
    brush["style"]["smooth"].update(stroke_width=2,stroke_color=dict(r=0,g=0,b=1,a=1))
    x,y=25+(i%40)*15,30+(i//40)*10
    brush["path"]=dict(start=pt(x,y),segments=[dict(lineto=dict(end=pt(x+8,y+5)))])
    layer=copy.deepcopy(layers[ink])
    layer["value"].update(layer={"user_layer":0},t=i+1)
    snap["stroke_components"].append(item)
    snap["chrono_components"].append(layer)
snap["chrono_counter"]=1200
Path("Dense.rnote").write_bytes(gzip.compress(json.dumps(note).encode()))
