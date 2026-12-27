# Menrva Sentinel Nib for Papirus

For people already using Papirus-Dark or Papirus-Light. These original
application SVGs have size-specific 16, 22, 24, 32, 48 and 64px paths
and use the desktop entry's existing `Icon=menrva`. The declared
`32x32@2x/apps` slot in both themes contains the byte-identical chosen
64px artwork, so the high-density variant is not an enlargement of 32px.

```sh
python3 install.py --dry-run
python3 install.py
```

Installs the app-specific SVGs under your XDG user icon directory, without
changing desktop theme settings, system package data, or overwriting a
different existing icon. You may need to refresh the desktop icon cache
or reselect the theme. There is no required root action.

Design follows the Papirus project design notes:
https://github.com/PapirusDevelopmentTeam/papirus-icon-theme/blob/master/tools/work/DESIGN.md
