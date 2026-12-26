#!/usr/bin/env python3
"""The text of a release, in Markdown, on stdout.

    tools/release-notes.py --version 0.1.0 --signed-macos no --signed-windows no

It begins by saying whether the packages are signed: who downloads them has to
know what to expect before opening them.
"""

import argparse
import sys

SIGNATURES = {
    (False, False): (
        "**I pacchetti di questa versione non sono firmati** con un certificato di "
        "Microsoft o di Apple: alla prima apertura Windows e macOS li bloccano. "
        "Più sotto c'è come aprirli."
    ),
    (True, False): (
        "L'app per macOS è firmata, la riga di comando per macOS no. "
        "**Il pacchetto per Windows non è firmato**: "
        "alla prima apertura Windows lo blocca. Più sotto c'è come aprirlo."
    ),
    (False, True): (
        "Il pacchetto per Windows è firmato. **Il pacchetto per macOS non è firmato** "
        "con un certificato di Apple: alla prima apertura macOS lo blocca. "
        "Più sotto c'è come aprirlo."
    ),
    (True, True): (
        "Il pacchetto per Windows e l'app per macOS sono firmati, "
        "la riga di comando per macOS no."
    ),
}

FILES = """\
## Quale file scaricare

| Sistema | File |
|---|---|
| Windows 10 e 11 (x64) | `Fatture_{v}_windows_x64-setup.exe` |
| macOS 11 o successivo (Intel e Apple Silicon) | `Fatture_{v}_macos_universal.dmg` |
| Linux x64, senza installazione | `Fatture_{v}_linux_x64.AppImage` |
| Linux x64, Debian e Ubuntu | `Fatture_{v}_linux_x64.deb` |
| Riga di comando per Windows | `invoice_{v}_windows_x64.zip` |
| Riga di comando per macOS | `invoice_{v}_macos_universal.tar.gz` |
| Riga di comando per Linux | `invoice_{v}_linux_x64.tar.gz` |
| Somme di controllo di tutti i file | `SHA256SUMS.txt` |"""

WINDOWS = """\
## Windows: la prima apertura

SmartScreen mostra «PC protetto da Windows». Fate clic su «Ulteriori informazioni», poi su «Esegui comunque»."""

MACOS = """\
## macOS: la prima apertura

1. Aprite il file `.dmg`, trascinate Fatture in Applicazioni e apritela: macOS la blocca.
2. In Impostazioni di Sistema → Privacy e sicurezza, più in basso, fate clic su «Apri comunque» e confermate.

Dopo il passaggio a una versione nuova macOS può chiedere di nuovo il permesso di leggere dal portachiavi le password delle caselle PEC."""

# Always: the workflow signs the app only.
MACOS_CLI = """\
## macOS: la riga di comando

La riga di comando per macOS non è firmata con un certificato di Apple. Se macOS la blocca, aprite il Terminale nella cartella in cui l'avete estratta ed eseguite `xattr -d com.apple.quarantine invoice`."""

LINUX = """\
## Linux

L'AppImage va resa eseguibile: `chmod +x Fatture_{v}_linux_x64.AppImage`. Se non parte, installate il pacchetto `fuse3` oppure avviatela dal terminale aggiungendo `--appimage-extract-and-run`. Il pacchetto `.deb` si installa con `sudo apt install ./Fatture_{v}_linux_x64.deb`."""

OVER = """\
## Se avete già Fatture

Installate questa versione sopra la versione precedente, senza disinstallarla: impostazioni, contrassegni, caselle PEC e password restano. L'AppImage si sostituisce con il file nuovo."""

SUMS = """\
## Controllare i file scaricati

Scaricate anche `SHA256SUMS.txt` nella stessa cartella e, da lì:

- **Windows** (PowerShell): `Get-FileHash .\\Fatture_{v}_windows_x64-setup.exe`, e confrontate il risultato con la riga del file in `SHA256SUMS.txt` (maiuscole e minuscole non contano);
- **macOS**: `shasum -a 256 --ignore-missing -c SHA256SUMS.txt`;
- **Linux**: `sha256sum --ignore-missing -c SHA256SUMS.txt`.

Su macOS e Linux accanto al nome del file deve comparire `OK`."""


def text(version: str, macos: bool, windows: bool) -> str:
    parts = [SIGNATURES[macos, windows], FILES]
    if not windows:
        parts.append(WINDOWS)
    if not macos:
        parts.append(MACOS)
    parts += [MACOS_CLI, LINUX, OVER, SUMS]
    return "\n\n".join(parts).replace("{v}", version) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description="Prints the text of a release.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--signed-macos", required=True, choices=["yes", "no"])
    parser.add_argument("--signed-windows", required=True, choices=["yes", "no"])
    args = parser.parse_args()
    # The accents, whatever the locale of the machine.
    sys.stdout.reconfigure(encoding="utf-8")
    print(text(args.version, args.signed_macos == "yes", args.signed_windows == "yes"), end="")


if __name__ == "__main__":
    main()
