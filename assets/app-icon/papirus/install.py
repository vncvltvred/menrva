#!/usr/bin/env python3
"""Install the selected Menrva icon user-locally, without changing Papirus."""
import argparse,os
from pathlib import Path
def main():
 p=argparse.ArgumentParser(description=__doc__)
 p.add_argument("--dest",type=Path,default=Path(os.environ.get("XDG_DATA_HOME",str(Path.home()/".local/share")))/"icons")
 p.add_argument("--dry-run",action="store_true");a=p.parse_args()
 root=Path(__file__).resolve().parent;files=[]
 for theme in ("Papirus-Light","Papirus-Dark"):
  for size in ("16x16","22x22","24x24","32x32","48x48","64x64","32x32@2x"):
   rel=Path(theme)/size/"apps/menrva.svg";target=a.dest/rel;data=(root/rel).read_bytes()
   if target.exists() or target.is_symlink():
    if target.is_symlink() or not target.is_file() or target.read_bytes()!=data:p.error(f"existing different icon: {target}; move it aside or keep it")
    continue
   files.append((target,data))
 if a.dry_run:
  print(*(str(f) for f,_ in files),sep="\n");return
 made=[]
 try:
  for f,data in files:
   f.parent.mkdir(parents=True,exist_ok=True)
   with f.open("xb") as out:made.append(f);out.write(data)
 except OSError:
  for f in made:f.unlink(missing_ok=True)
  raise
 print(f"Installed {len(made)} Menrva SVGs. Select installed Papirus-Dark or Papirus-Light.")
if __name__=="__main__":main()
