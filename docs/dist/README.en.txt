Lenpitsu
========

A word processor that connects to the AI app you already use (Claude Desktop, Codex,
LM Studio and other apps that support MCP), so that you can write and edit together.
Documents are saved as EPUB 3. Free, under the MIT License. For Windows.


Getting started
---------------
1. Extract this zip to any folder you can write to.
   Keep lenpitsu.exe and lenpitsu-mcp.exe in the same folder.
2. Open lenpitsu.exe.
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
Columns are not available yet.
Manuscript paper does not show text formatting or the table of contents, and shows
tables, math and pictures as text only.


If you see "Windows protected your PC"
--------------------------------------
This trial version is not signed yet, so Windows may ask you to confirm when you open
it for the first time.
If the SHA-256 value on the download page is the same as the value of your zip, you
have the same file that was published. To get the value, run this in PowerShell:

    Get-FileHash .\Lenpitsu-(version)-windows-x64.zip

If the values differ, do not open it. Download it again from the download page.


What is inside
--------------
lenpitsu.exe              The word processor
lenpitsu-mcp.exe          Connects AI apps to Lenpitsu (you do not open this yourself)
lenpitsu.mcpb             Extension for Claude Desktop. Not needed if you use Connect.
                          To use it, open Lenpitsu once, then drag this file into the
                          Claude Desktop window. Do not use both.
fonts.toml                List of the fonts you can get from inside Lenpitsu
languages\                How to add a display language, with the English file as a sample
LICENSE.txt               License of Lenpitsu
THIRD-PARTY-LICENSES.txt  Licenses of other software contained in Lenpitsu
RUST-LIBRARY-LICENSES.html
                          Licenses of the Rust standard library

You can also see the licenses in the app: File tab, About Lenpitsu. The version and
other details to include when you report a problem can be copied there too.


Adding fonts to the list
------------------------
The list in the Add fonts window is in fonts.toml. The start of that file explains the
format (in Japanese). After you change it, start Lenpitsu again.
Write your own fonts in %APPDATA%\PostWord\my-fonts.toml in the same format. That file
stays when you replace Lenpitsu with a new version.


Removing Lenpitsu
-----------------
Choose Disconnect for each AI app you connected, then delete the extracted folder.
Settings are in %APPDATA%\PostWord. Autosaved files and logs are in
%LOCALAPPDATA%\PostWord. Before Lenpitsu first saves over an EPUB made by another app,
it keeps a copy of the original in %LOCALAPPDATA%\PostWord\originals. To go back, open
the copy and save it under another name. Delete those folders too if you no longer need them.
