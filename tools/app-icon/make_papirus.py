"""Generate the selected artwork in all Papirus app icon sizes (Python only)."""
from pathlib import Path
SIZES={16:0,22:1,24:2,32:2,48:4,64:4}
PALETTES={
 "Papirus-Light":dict(bg="#672634",gold="#f1c893",ruby="#d67d86",teal="#72e4d0",eye="#f5d9ad"),
 "Papirus-Dark":dict(bg="#813b49",gold="#ffdb9e",ruby="#eda0a6",teal="#81f2dc",eye="#ffe5bc"),
}
def svg(n,theme):
 p=PALETTES[theme];m=SIZES[n];e=n-2*m
 def q(v): return f'{round((m+e*v/512)*2)/2:g}'
 def xy(x,y):return f'{q(x)} {q(y)}'
 def pol(points,col):return '<path d="M'+' L'.join(xy(x,y) for x,y in points)+f' Z" fill="{col}"/>'
 def mirror(points):return [(512-x,y) for x,y in points[::-1]]
 face=f'M{xy(42,25)} L{xy(151,102)} Q{xy(256,70)} {xy(361,102)} L{xy(470,25)} L{xy(477,253)} Q{xy(477,410)} {xy(256,486)} Q{xy(35,410)} {xy(35,253)} Z'
 hi=f'<path d="M{xy(42,25)} L{xy(151,102)} Q{xy(256,70)} {xy(361,102)} L{xy(470,25)}" fill="none" stroke="white" stroke-opacity=".13" stroke-width="1" stroke-linejoin="round"/>'
 left=[(83,125),(140,140),(140,340),(83,312)]
 broad=[(140,140),(256,239),(372,140),(372,203),(256,312),(140,203)]
 teal=[(256,239),(372,140),(372,203),(256,312)]
 eyes=[(151,251),(226,293),(159,313)]
 nib=[(224,331),(256,313),(288,331),(268,387),(256,426),(244,387)]
 parts=[pol(left,p["gold"]),pol(broad,p["ruby"]),pol(teal,p["teal"]),pol(mirror(left),p["gold"]),pol(eyes,p["eye"]),pol(mirror(eyes),p["eye"]),pol(nib,p["gold"])]
 if n>=32:
  r=round((288-224)*e/512/9*2)/2
  if r>=.5:
   parts.append(f'<circle cx="{q(256)}" cy="{q(344)}" r="{r:g}" fill="{p["bg"]}"/>')
   parts.append(f'<path d="M{xy(256,355)} L{xy(256,397)}" stroke="{p["bg"]}" stroke-width="{max(.5,round(e/512*7*2)/2):g}"/>')
 return f'<svg xmlns="http://www.w3.org/2000/svg" width="{n}" height="{n}" viewBox="0 0 {n} {n}"><title>Menrva Sentinel Nib — {theme}</title><path d="{face}" fill="#000" opacity=".2" transform="translate(0 {min(1,m)})"/><path d="{face}" fill="{p["bg"]}"/>{hi}{"".join(parts)}</svg>\n'
if __name__=="__main__":
 root=Path(__file__).resolve().parents[2]/"assets/app-icon/papirus"
 for theme in PALETTES:
  for n in SIZES:
   f=root/theme/f"{n}x{n}"/"apps/menrva.svg";f.parent.mkdir(parents=True,exist_ok=True);f.write_text(svg(n,theme))
  # Papirus explicitly declares logical 32px at scale 2; use the selected
  # higher-density 64px original without resampling or changing its design.
  f=root/theme/"32x32@2x"/"apps/menrva.svg";f.parent.mkdir(parents=True,exist_ok=True);f.write_text(svg(64,theme))
