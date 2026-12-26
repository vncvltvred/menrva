#!/usr/bin/env python3
"""Selected Menrva Sentinel Nib icon. Original vector artwork; no raster inputs."""
from html import escape
KEY="c6-nib"
# Exact geometry of the selected C6 Sentinel, before its Papirus size-specific snapping.
FACE="M42 25 L151 102 Q256 70 361 102 L470 25 L477 253 Q477 410 256 486 Q35 410 35 253 Z"
BROW="M140 140 L256 239 L372 140 L372 203 L256 312 L140 203 Z"
TEAL="M256 239 L372 140 L372 203 L256 312 Z"
LEFT="M83 125 L140 140 L140 340 L83 312 Z"
RIGHT="M429 312 L372 340 L372 140 L429 125 Z"
EYE_L="M151 251 L226 293 L159 313 Z"
EYE_R="M353 313 L286 293 L361 251 Z"
NIB="M224 331 L256 313 L288 331 L268 387 L256 426 L244 387 Z"
DEFS='''<defs>
<linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#642535"/><stop offset=".55" stop-color="#36111C"/><stop offset="1" stop-color="#0C0B10"/></linearGradient>
<linearGradient id="face" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#9A4350"/><stop offset=".50" stop-color="#6B263A"/><stop offset="1" stop-color="#33121F"/></linearGradient>
<linearGradient id="gold" x1="0" y1="0" x2=".8" y2="1"><stop stop-color="#FFE4B1"/><stop offset=".58" stop-color="#F0C892"/><stop offset="1" stop-color="#D49B65"/></linearGradient>
<linearGradient id="ruby" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#E79BA1"/><stop offset=".65" stop-color="#BE626B"/><stop offset="1" stop-color="#A14A58"/></linearGradient>
<linearGradient id="teal" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#AEF9E1"/><stop offset=".60" stop-color="#66E2CF"/><stop offset="1" stop-color="#3FAEA5"/></linearGradient>
</defs>'''
def path(d,fill,extra=""):
    return f'<path d="{d}" fill="{fill}" {extra}/>'
def face(detail):
    f="url(#face)" if detail else "#672634"
    g="url(#gold)" if detail else "#F0C892"
    r="url(#ruby)" if detail else "#D67D86"
    t="url(#teal)" if detail else "#72E4D0"
    body=path(FACE,f)+path(LEFT,g)+path(BROW,r)+path(TEAL,t)+path(RIGHT,g)+path(EYE_L,"#F5D9AD")+path(EYE_R,"#F5D9AD")+path(NIB,g)
    if detail:
        # True fountain-pen nib: the vent and slit share the face colour.
        body+= '<circle cx="256" cy="344" r="7" fill="#542030"/><path d="M256 355 V397" stroke="#542030" stroke-width="7" stroke-linecap="round"/>'
        body+=path("M42 25 L151 102 Q256 70 361 102 L470 25","none",'stroke="white" stroke-width="2.5" stroke-opacity=".17" stroke-linejoin="round"')
    return body
def svg(key=KEY,detail=True,square=False):
    assert key==KEY
    back='<rect width="512" height="512" fill="url(#bg)"/>' if square else ''
    # Apple masks a full-bleed background. Desktop uses the actual owl silhouette.
    factor=".78" if square else ".86"
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><title>Menrva — Sentinel Nib</title>{DEFS}{back}<g transform="translate(256 256) scale({factor}) translate(-256 -256)">{face(detail)}</g></svg>'
def adaptive_source(detail,kind):
    tag='<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><title>Menrva Sentinel Nib</title>'
    if kind=="background":return tag+DEFS+'<rect width="512" height="512" fill="url(#bg)"/></svg>'
    if kind=="foreground":
        return tag+DEFS+'<g transform="translate(256 256) scale(.46) translate(-256 -256)">'+face(detail)+'</g></svg>'
    # Android system tint: use a true alpha cutout for the M and eyes.
    # Negative-space logo remains recognisable instead of a solid generic owl.
    cutouts=''.join(path(d,"#000") for d in (LEFT,BROW,RIGHT,EYE_L,EYE_R,NIB))
    return tag+f'<defs><mask id="owl" maskUnits="userSpaceOnUse" x="0" y="0" width="512" height="512"><rect width="512" height="512" fill="#000"/>{path(FACE,"#fff")}{cutouts}</mask></defs><g transform="translate(256 256) scale(.46) translate(-256 -256)">{path(FACE,"#fff",extra="mask=\"url(#owl)\"")}</g></svg>'
