#!/usr/bin/env python3
"""Install the selected Menrva icon user-locally, without changing Papirus."""
import argparse,os,tempfile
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
 installed=install_files(files)
 print(f"Installed {installed} Menrva SVGs. Select installed Papirus-Dark or Papirus-Light.")

def install_files(files):
 # Publish each fully written icon with an atomic create-only hard link
 # from a private sibling directory. A late failure must not unlink an
 # earlier public pathname, which might now belong to another writer.
 installed=0
 for target,data in files:
  target.parent.mkdir(parents=True,exist_ok=True)
  with tempfile.TemporaryDirectory(prefix=".menrva-icon-",dir=target.parent) as private:
   staged=Path(private)/"icon.svg"
   with staged.open("xb") as out:
    out.write(data)
    out.flush()
    os.fsync(out.fileno())
   staged.chmod(0o644)
   os.link(staged,target)
  installed+=1
 return installed

if __name__=="__main__":main()
