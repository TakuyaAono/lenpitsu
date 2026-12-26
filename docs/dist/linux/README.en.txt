Lenpitsu for Linux (preview)
============================

A word processor that connects to the AI app you already use (Claude Desktop, Codex,
LM Studio and other apps that support MCP), so that you can write and edit together.
Documents are saved as EPUB 3. Free, under the MIT License. For 64-bit (x86_64) Linux.


What you need
-------------
- Linux with glibc 2.35 or later (such as Ubuntu 22.04 or Debian 12) and a desktop
- A Japanese font. On Ubuntu and Debian:

      sudo apt install fonts-noto-cjk

- The file and print dialogs come from the desktop (xdg-desktop-portal), which GNOME
  and KDE normally include.
- Asking the AI to proofread, and opening links and folders, uses xdg-utils, which is
  also normally installed.


Getting started
---------------
1. Extract the archive to any folder you can write to.

      tar -xzf Lenpitsu-(version)-linux-x64.tar.gz

   Keep lenpitsu and lenpitsu-mcp in the same folder.
   If your system has no Japanese font, install one first (see above). Without one,
   Japanese text appears as empty boxes.
2. Open lenpitsu. To add it to the applications menu, run add-to-menu.sh in the same
   folder from a terminal (no administrator rights needed).

      ./add-to-menu.sh

3. To connect an AI app, open Connecting AI in Settings (or on the AI tab), and
   choose Connect next to your app. Changes from the AI do not go into your text until
   you accept them (this is the initial setting).


No warranty
-----------
- Lenpitsu is a preview that is still in development. Keep a copy of any document that
  matters to you before you use it
- Lenpitsu is provided "as is", without warranty of any kind, and the author is not
  liable for any damage arising from its use. See LICENSE.txt (MIT License) for the full
  terms


What it does not do yet
-----------------------
Table of contents, columns, and changing themes or styles are not
available yet. Their buttons are gray, and pointing at one tells you so.
Manuscript paper does not show text formatting, and shows tables, math and pictures as
text only.

On Linux, these are not available either:
- Downloading fonts from inside Lenpitsu (fonts installed on your system work)
- Connecting through the Claude Desktop extension or a URL (HTTP). Use Connect instead


Checking that you have the published file
-----------------------------------------
If the value from this command is the same as the SHA-256 value on the download page,
you have the same file that was published. If the values differ, do not open it.
Download it again from the download page.

    sha256sum Lenpitsu-(version)-linux-x64.tar.gz


What is inside
--------------
lenpitsu                  The word processor
lenpitsu-mcp              Connects AI apps to Lenpitsu (you do not open this yourself)
add-to-menu.sh            Adds Lenpitsu to the applications menu, or removes it
lenpitsu.png              Icon
languages/                How to add a display language, with the English file as a sample
LICENSE.txt               License of Lenpitsu
THIRD-PARTY-LICENSES.txt  Licenses of other software contained in Lenpitsu
RUST-LIBRARY-LICENSES.html
                          Licenses of the Rust standard library

You can also see the licenses in the app: File tab, About Lenpitsu. The version and
other details to include when you report a problem can be copied there too.


Removing Lenpitsu
-----------------
Choose Disconnect for each AI app you connected, run ./add-to-menu.sh --remove if you
added it to the menu, then delete the extracted folder.
Settings are in ~/.config/lenpitsu. Autosaved files, version history and logs are in
~/.local/share/lenpitsu. Delete those folders too if you no longer need them, including
the version history.
