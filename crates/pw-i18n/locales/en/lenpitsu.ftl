# UI text of Lenpitsu (連筆), English.
# Format: Fluent (https://projectfluent.org/). Keys are English; translate only the text.
# To add a language, copy this file to locales/<language tag>/lenpitsu.ftl and translate the text.

## Language and product name

language-name = English
# Product name (window title etc.): "Lenpitsu (連筆)"
-brand = Lenpitsu (連筆)
brand-short = Lenpitsu (連筆)
app-title = { -brand }

## Commands (label; .icon: 1-2 characters drawn in the icon box; .tip: tooltip; .aliases: search aliases separated by |)
## Labels are Lenpitsu's own names. Word's names go only in .aliases.

cmd-file-new = Start new
    .icon = +
    .tip = Create a new document
    .aliases = New|Blank document
cmd-file-open = Open a file
    .icon = O
    .tip = Open an EPUB document
    .aliases = Open
cmd-file-save = Save to file
    .icon = S
    .tip = Save the document
    .aliases = Save
cmd-file-save_as = Save under a new name
    .icon = S+
    .tip = Save with a different name or place
    .aliases = Save As
cmd-file-export_pdf = Write out PDF
    .icon = P
    .tip = Create a PDF
    .aliases = Create PDF/XPS|Export|PDF
cmd-file-export_docx = Write out docx
    .icon = W
    .tip = Create a docx file
    .aliases = Export|Change File Type|docx
cmd-file-export_md = Write out Markdown
    .icon = M
    .tip = Create a Markdown file
    .aliases = Export|Markdown
cmd-file-export_epub_fixed = Write out fixed EPUB
    .icon = E
    .tip = Create an EPUB with only the author layout
    .aliases = Export|Fixed layout
cmd-file-export_epub_reflow = Write out reflowable EPUB
    .icon = R
    .tip = Create a separate EPUB with only the reflowable rendition (where and how this document is saved does not change)
    .aliases = Export|Reflow|Reflowable|リフロー
cmd-file-print = Print out
    .icon = Pr
    .tip = Print the document
    .aliases = Print
cmd-home-undo = Take back
    .icon = Un
    .tip = Take back the last action
    .aliases = Undo
cmd-home-redo = Do again
    .icon = Re
    .tip = Do again what you took back
    .aliases = Redo|Repeat
cmd-home-paste = Put in
    .icon = Pa
    .tip = Put in the clipboard contents
    .aliases = Paste
cmd-home-cut = Cut out
    .icon = Ct
    .tip = Cut out the selection
    .aliases = Cut
cmd-home-copy = Take a copy
    .icon = Cp
    .tip = Copy the selection to the clipboard
    .aliases = Copy
cmd-home-bold = Make bold
    .icon = B
    .tip = Make the text bold
    .aliases = Bold
cmd-home-italic = Make slanted
    .icon = I
    .tip = Make the text slanted
    .aliases = Italic
cmd-home-underline = Line under
    .icon = U
    .tip = Draw a line under the text
    .aliases = Underline
cmd-home-strike = Line through
    .icon = S
    .tip = Draw a line through the text
    .aliases = Strikethrough
cmd-home-superscript = Raise small
    .icon = Sp
    .tip = Make the text small and raised
    .aliases = Superscript
cmd-home-subscript = Lower small
    .icon = Sb
    .tip = Make the text small and lowered
    .aliases = Subscript
cmd-home-bullets = Bullet list
    .icon = ・
    .tip = Turn paragraphs into a bulleted list
    .aliases = Bullets
cmd-home-numbering = Numbered list
    .icon = 1.
    .tip = Turn paragraphs into a numbered list
    .aliases = Numbering
cmd-home-indent_less = Less indent
    .icon = ←
    .tip = Make the list item one level shallower
    .aliases = Decrease Indent
cmd-home-indent_more = More indent
    .icon = →
    .tip = Make the list item one level deeper
    .aliases = Increase Indent
cmd-home-style_body = Body text
    .icon = T
    .tip = Make it an ordinary paragraph
    .aliases = Normal|Normal style
cmd-home-heading1 = Large heading
    .icon = H1
    .tip = Make it the largest heading
    .aliases = Heading 1
cmd-home-heading2 = Medium heading
    .icon = H2
    .tip = Make it the second-largest heading
    .aliases = Heading 2
cmd-home-heading3 = Small heading
    .icon = H3
    .tip = Make it the third-largest heading
    .aliases = Heading 3
cmd-home-find = Look for
    .icon = F
    .tip = Look for text in the document
    .aliases = Find|Search|Navigation
cmd-home-replace = Swap text
    .icon = R
    .tip = Look for text and swap it
    .aliases = Replace
cmd-home-select_all = Pick everything
    .icon = A
    .tip = Select the whole document
    .aliases = Select All
cmd-insert-table = Add a table
    .icon = Tb
    .tip = Add a table
    .aliases = Table|Insert Table
cmd-insert-image = Add an image
    .icon = Im
    .tip = Add an image
    .aliases = Picture|Pictures|Insert Picture
cmd-insert-math = Add math
    .icon = Σ
    .tip = Add math written in LaTeX
    .aliases = Equation|Insert Equation
cmd-insert-footnote = Add a footnote
    .icon = Fn
    .tip = Add a footnote
    .aliases = Insert Footnote|Footnote
cmd-insert-ruby = Add reading aid
    .icon = Ru
    .tip = Add ruby (reading aid) to the text
    .aliases = Phonetic Guide|Ruby|Furigana
cmd-insert-tcy = Sideways in vertical
    .icon = Tc
    .tip = Set digits etc. sideways inside vertical text
    .aliases = Horizontal in Vertical|Tate-chu-yoko
cmd-insert-page_break = New page here
    .icon = Pb
    .tip = Start a new page here
    .aliases = Page Break|Insert Page Break
cmd-insert-toc = Make contents
    .icon = TC
    .tip = Make a table of contents from the headings
    .aliases = Table of Contents
cmd-design-theme = Pick a theme
    .icon = Th
    .tip = Pick the look of the whole document
    .aliases = Themes
cmd-design-colors = Color sets
    .icon = Co
    .tip = Pick colors for headings etc.
    .aliases = Colors
cmd-design-fonts = Typeface sets
    .icon = Ft
    .tip = Pick typefaces for headings and body
    .aliases = Fonts|Theme Fonts
cmd-design-edit_styles = Adjust styles
    .icon = St
    .tip = Adjust the heading and body styles
    .aliases = Modify Style|Styles
cmd-layout-paper = Paper
    .icon = Pa
    .tip = Pick the paper size
    .aliases = Size|Paper Size
cmd-layout-margins = Set margins
    .icon = Mg
    .tip = Set the page margins
    .aliases = Margins
cmd-layout-orientation = Paper direction
    .icon = Or
    .tip = Make the paper portrait or landscape
    .aliases = Orientation
cmd-layout-yokogaki = Horizontal writing
    .icon = H
    .tip = Write the document horizontally
    .aliases = Text Direction|Horizontal
cmd-layout-genko = Vertical on manuscript grid
    .icon = V
    .tip = Write vertically on a manuscript-paper grid
    .aliases = Text Direction|Vertical|Manuscript Setup
cmd-layout-grid = Grid settings
    .icon = #
    .tip = Set characters per line, lines and character size
    .aliases = Manuscript Setup|Characters and lines
cmd-layout-columns = Split into columns
    .icon = ||
    .tip = Split the text into several columns
    .aliases = Columns
cmd-review-accept = Take the proposal
    .icon = OK
    .tip = Put the AI proposal into the text
    .aliases = Accept|Accept Change
cmd-review-reject = Turn down the proposal
    .icon = No
    .tip = Close the AI proposal without putting it in
    .aliases = Reject|Reject Change
cmd-review-prev = Earlier proposal
    .icon = <
    .tip = Go to the previous proposal
    .aliases = Previous|Previous Change
cmd-review-next = Later proposal
    .icon = >
    .tip = Go to the next proposal
    .aliases = Next|Next Change
cmd-review-accept_all_but_delete = Take all but deletions
    .icon = All
    .tip = Put in all proposals except deletions
    .aliases = Accept All Changes
cmd-review-word_count = Count characters
    .icon = Wc
    .tip = Count the characters in the text
    .aliases = Word Count|Character count
cmd-review-proofread = Ask AI to proofread
    .icon = Pf
    .tip = Ask the connected AI to proofread
    .aliases = Spelling & Grammar|Editor|Proofing
cmd-ai-connect = Connecting AI
    .icon = AI
    .tip = Set up how the AI (MCP client) connects
    .aliases = Connection settings|MCP
cmd-ai-read_only = AI reads only
    .icon = R
    .tip = Let the AI only read the document
    .aliases = Read-only|Permission
cmd-ai-approval = Check before adding
    .icon = Ap
    .tip = Check AI changes before they go into the text
    .aliases = Approval|Permission
cmd-ai-auto = Add automatically
    .icon = Au
    .tip = Put AI changes into the text right away
    .aliases = Auto-approve|Permission
cmd-ai-protect = Keep from AI
    .icon = Lk
    .tip = Do not let the AI rewrite the selected paragraphs
    .aliases = Protected range|Restrict Editing
cmd-ai-log = Activity record
    .icon = Lg
    .tip = See the record of AI actions
    .aliases = Operation log
cmd-ai-revert = Roll back AI changes
    .icon = Rv
    .tip = Roll back all changes the AI put in
    .aliases = Revert AI changes
cmd-view-edit = Writing view
    .icon = Ed
    .tip = Show the text as flowing text and write
    .aliases = Edit view|Draft|Web Layout
cmd-view-page = See as pages
    .icon = Pg
    .tip = See the author-layout pages (no direct editing)
    .aliases = Page view|Print Layout|Read Mode
cmd-view-outline = Heading list
    .icon = Ol
    .tip = Show the list of headings on the left
    .aliases = Outline|Navigation Pane
cmd-view-proposals = Proposal list
    .icon = Pp
    .tip = Show the AI proposals on the right
    .aliases = Proposals panel|Reviewing Pane
cmd-view-zoom_in = View larger
    .icon = +
    .tip = Show the text larger
    .aliases = Zoom|Zoom In
cmd-view-zoom_out = View smaller
    .icon = -
    .tip = Show the text smaller
    .aliases = Zoom|Zoom Out
cmd-view-zoom_100 = Actual size
    .icon = 1
    .tip = Show the text at actual size
    .aliases = 100%
cmd-view-ribbon_compact = One-line ribbon
    .icon = =
    .tip = Make the ribbon a thin single line
    .aliases = Collapse the Ribbon|Ribbon Display Options|Simplified Ribbon
cmd-view-command_search = Find a command
    .icon = ?
    .tip = Find a command by name and run it
    .aliases = Search|Tell me|What do you want to do

## Ribbon (tab names follow Word; group names are Lenpitsu's own)

tab-file = File
tab-home = Home
tab-insert = Insert
tab-design = Design
tab-layout = Layout
tab-review = Review
tab-ai = AI
tab-view = View
group-file-document = Document
group-file-export = Write out
group-file-print = Print
group-home-undo = Take back
group-home-clipboard = Cut & paste
group-home-font = Text style
group-home-paragraph = Paragraph shape
group-home-styles = Headings & body
group-home-find = Look for
group-insert-table = Table
group-insert-image = Images
group-insert-math = Math
group-insert-notes = Notes & contents
group-insert-japanese = Japanese
group-insert-page = Page
group-design-theme = Theme
group-design-look = Look
group-design-styles = Styles
group-layout-page = Page
group-layout-direction = Writing direction
group-layout-columns = Columns
group-layout-document = Document
group-review-proposals = AI proposals
group-review-writing = Writing
group-ai-connect = Connection
group-ai-permission = AI access for this document
group-ai-record = Record
group-view-views = Views
group-view-show = Show
group-view-zoom = Zoom
group-view-ribbon = Ribbon
ribbon-expand = ▼ Expand ribbon
    .tip = Return the ribbon to its normal size
ribbon-collapse = ▲ One line
    .tip = Make the ribbon a thin single line
ribbon-more = More commands
command-search = Find a command
    .hint = Find a command (Alt+Q)
    .none = Nothing found
    .via-alias = ({ $alias })
# First line of a button tooltip when it has a shortcut
command-with-shortcut = { $label } ({ $shortcut })

## Main window

untitled = Untitled
# Window title. $dirty is "● " when there are unsaved changes
window-title = { $dirty }{ $title } - { -brand }
proposal-apply-failed = Could not apply the proposal: { $error }
status-chars = { $count ->
    [one] { $count } character
   *[other] { $count } characters
}
status-paragraphs = { $count ->
    [one] { $count } paragraph
   *[other] { $count } paragraphs
}
status-mode-yokogaki = Horizontal (writing view)
status-saved = Saved: { $file }
status-unsaved-changes = Unsaved changes: { $file }
status-never-saved = Not saved yet
outline-title = Headings
outline-empty-heading = (empty heading)
outline-none = Headings you add will be listed here
ai-log-title = AI activity record
ai-permission-changed = AI permission: { $policy }
word-count-result = { $all } characters ({ $no_space } without spaces), { $paragraphs } paragraphs
ime-tsf = Text input: TSF
ime-tsf-failed = Text input: cannot use TSF ({ $error })
ime-none = Text input: none
ime-unsupported = Text input: unsupported OS

## Connecting AI

connect-title = Connecting AI
connect-manual = Other clients (set up by hand)
connect-listening = Listening: { $address }
connect-listen-failed = Cannot listen: { $error }
connect-not-listening = Not listening
connect-pipe-note = Connections are accepted only from this PC (a named pipe for the same user). Other PCs cannot connect.
connect-json-intro = Add the following to the settings of a client that starts MCP servers.
connect-json-name = Client settings (JSON)
connect-copy-json = Copy settings
connect-port = Port
connect-http-enable = Also listen over HTTP (for clients that connect by URL)
connect-http-note = Listens only on 127.0.0.1 and accepts only requests that carry the token. Requests from browsers are refused. The token is kept in Windows Credential Manager.
connect-http-intro = Add the URL and token to the client settings (do not show the token to anyone).
connect-copy-http = Copy HTTP settings
connect-regenerate-token = Make a new token
    .tip = Use this if you think the token has leaked. Clients using the old token cannot connect until their settings are updated
connect-regenerate-failed = Cannot make a new token: { $error }

## AI proposals

policy-read-only = Read only
policy-approval = Approval
policy-auto = Auto-approve
connect-token-failed = Cannot prepare the token: { $error }
ai-status-listening = AI listening
ai-status-failed = AI cannot listen
ai-status-none = AI not connected
ai-status-pending = { $count } awaiting approval
# Wrap text in parentheses
in-parens = { " " }({ $text })
ai-proposal = AI proposal
panel-policy-read-only = The AI only reads. Proposed changes are refused.
panel-policy-approval = AI changes do not go into the text until you approve them.
panel-policy-auto = AI changes go into the text right away (Ctrl+Z takes them back).
panel-empty = No proposals yet. They arrive from the AI (MCP client) through propose_edit.
panel-reject-reason = Reason for rejecting
    .hint = Optional. The AI will see it
panel-accept-all-but-delete = Accept all but deletions
panel-reject-all = Reject all
panel-reason = Reason: { $reason }
panel-jump = Go to this place in the text
panel-amended = Accepted after a human edit
panel-amend-text = Text to edit
panel-accept-amended = Accept my edited text
panel-cancel-amend = Stop editing
panel-amend = Edit
    .tip = Edit the proposed text before accepting it
panel-compare = Side by side
    .tip = Compare a large rewrite side by side
panel-revert = Roll back changes from this proposal
panel-accept-proposal = Accept this whole proposal
accept = Accept
reject = Reject
compare-title = Compare the rewrite side by side
compare-current = Current text
ai-log-empty = No AI activity yet.
seconds-ago = { $count ->
    [one] { $count } second ago
   *[other] { $count } seconds ago
}
minutes-ago = { $count ->
    [one] { $count } minute ago
   *[other] { $count } minutes ago
}
state-pending = Pending
state-accepted = Accepted
state-rejected = Rejected
state-stale = Out of date
    .edit = Out of date (the target was changed by hand)
state-partial = Partly accepted
state-reverted = Rolled back
# Result column of the activity record (built from the kind of result, not from the text returned to the AI)
log-documents = { $count ->
    [one] { $count } open document
   *[other] { $count } open documents
}
log-outline = { $count ->
    [one] Outline ({ $count } block)
   *[other] Outline ({ $count } blocks)
}
log-read = { $count ->
    [one] Read { $count } character
   *[other] Read { $count } characters
}
log-read-more = { $count ->
    [one] Read { $count } character (more follows)
   *[other] Read { $count } characters (more follows)
}
log-search = { $count ->
    [one] { $count } match
   *[other] { $count } matches
}
log-search-capped = { $count } matches (stopped at the limit)
log-layout = Layout information
log-proposed-pending = Proposal { $id } (waiting for approval)
log-proposed-applied = Proposal { $id } (applied automatically)
log-proposed-confirm = Proposal { $id } (large deletion, waiting for confirmation)
log-status = Proposal { $id }: { $state }
log-failed-not-open = Failed: that document is not open
log-failed-no-block = Failed: the target block does not exist
log-failed-no-proposal = Failed: that proposal does not exist
log-failed-bad-request = Failed: the request was not valid
log-failed-refused = Refused (read-only permission, a protected block, a change after reading, etc.)
# Shown when hovering over a failed line. $text is the English text returned to the AI
log-sent-to-ai = Returned to the AI: { $text }
edit-replace = Replace
edit-insert = Insert
edit-delete = Delete
kind-change = make { $from } into { $to }
block-paragraph = paragraph
block-heading = heading { $level }
block-bullet = bullet item
block-numbered = numbered item

## Files

file-filter-epub = EPUB (Lenpitsu document)
file-filter-pdf = PDF
file-filter-docx = Word document (docx)
file-filter-md = Markdown
# "Save as type" in the save dialog
file-type-both = EPUB (both: author layout and reflowable)
file-type-reflow = EPUB (reflowable only)
file-opened = Opened: { $path }
file-opened-skipped = { " " }(skipped elements that cannot be read: { $elements })
file-open-failed = Cannot open: { $error }
file-saved = Saved: { $path }{ $pages }
file-saved-pages = { " " }({ $count ->
    [one] { $count } author-layout page
   *[other] { $count } author-layout pages
})
file-saved-reflow-only = { " " }(reflowable only)
file-exported = Written out: { $path }
file-export-failed = Cannot write out: { $error }
file-export-onto-self = Cannot write out over the file this document is saved in. Choose another name
file-save-failed = Cannot save: { $error }
# Unsaved changes and pending proposals
confirm-save-title = Save “{ $title }”?
confirm-unsaved = You have unsaved changes.
confirm-proposals-not-saved = { $count ->
    [one] { $count } pending AI proposal will be lost even if you save.
   *[other] { $count } pending AI proposals will be lost even if you save.
}
confirm-pending-proposals = { $count ->
    [one] { $count } proposal is waiting for your approval
   *[other] { $count } proposals are waiting for your approval
}
confirm-save-new = Save and start new
confirm-save-open = Save and open
confirm-save-close = Save and close
confirm-dont-save-new = Start new without saving
confirm-dont-save-open = Open without saving
confirm-dont-save-close = Close without saving
confirm-lose-new = Discard proposals and start new
confirm-lose-open = Discard proposals and open
confirm-lose-close = Discard proposals and close
confirm-lost-new = If you start a new document, AI proposals you have not accepted will be lost.
confirm-lost-open = If you open another file, AI proposals you have not accepted will be lost.
confirm-lost-close = If you close, AI proposals you have not accepted will be lost.
confirm-cancel = Cancel

## Recovering from autosave

recover-title = Some documents were closed without saving
recover-intro = You can restore them from the autosaved content.
recover-autosaved = Autosaved { $when }
recover-discard-warning = This cannot be undone.
recover-keep = Keep
recover-later = Decide later
recover-later-note = You will be asked again the next time Lenpitsu starts
recover-done-rest = Restored: { $title } (save to keep it). You will be asked about { $count } more the next time Lenpitsu starts
recover-unsaved-document = A document that was never saved
recover-restore = Restore
recover-discard = Discard
recover-save-first = Save the current document before restoring
recover-missing = Not found
recover-done = Restored: { $name } (save to keep it)
recover-failed = Cannot restore: { $error }
within-a-minute = within a minute
hours-ago = { $count ->
    [one] { $count } hour ago
   *[other] { $count } hours ago
}
days-ago = { $count ->
    [one] { $count } day ago
   *[other] { $count } days ago
}

## Startup

ui-font-missing = No Japanese UI font was found
log-write-failed = Cannot write the log: { $error }

## Registering with clients

client-not-installed = Not found
client-not-registered = Not connected yet
client-registered = Connected
client-elsewhere = Connected to Lenpitsu in another location ({ $path })
client-unreadable = Cannot read the settings ({ $error })
client-no-command = no command
client-config-not-object = The settings file has an unexpected shape (not a JSON object)
client-config-bad-servers = { $key } has an unexpected shape
client-not-found = { $client } was not found
client-run-failed = Cannot run { $client }: { $error }
client-connected = Connected to { $client }.
client-disconnected = Disconnected from { $client }. Reopen { $client } to apply.
client-change-failed = Cannot change the { $client } settings: { $error }
client-others = Also supported (not found on this PC): { $clients }
client-definition-bad = Cannot read the client definition file { $file }: { $error }
client-backup-failed = Cannot make a backup copy: { $error }
client-relay-missing = Cannot find the relay (postword-mcp.exe)
client-intro = Press a button and Lenpitsu adds itself to the client's settings.
client-connect = Connect to { $client }
client-disconnect = Disconnect from { $client }
client-changing = Changing the settings…

## Editing surface

# Name of the text area for screen readers
canvas-name = Document text
suggest-delete-paragraph = This proposal deletes the paragraph
suggest-accept-tip = Put this proposal into the text
suggest-reject-tip = Do not put this proposal in

## Display language

cmd-view-language = Display language
    .icon = Lg
    .tip = Choose the language of the screen (日本語, English, or a language whose file you added)
    .aliases = Language|Language preferences|Office display language
group-view-language = Language
language-title = Display language
language-follow-system = Follow the Windows display language ({ $system })
language-from-user = { " " }(added language file)
language-now = Current language: { $tag }
language-files-note = To add a language, put its language files (.ftl) in { $path }\<language tag>\.
language-changed = Display language set to { $tag }
language-save-failed = Cannot save the settings (the language was changed): { $error }
language-item = { $name } ({ $tag })
language-file-problems = There are problems in the language files you added:
# $count is the number of errors. The parts with errors are skipped; the other lines are used
language-file-syntax = { $path }: { $count ->
    [one] { $count } syntax error (that part is not used)
   *[other] { $count } syntax errors (those parts are not used)
}
language-file-unreadable = { $problem }

## Saving and opening (lower layer)
export-xhtml-unreadable = Cannot read the XHTML: { $error }
export-not-epub = Cannot open it as EPUB: { $error }
export-package-unreadable = Cannot read the package document: { $error }
export-no-rendition = There is no rendition
export-file-unreadable = Cannot read { $path }: { $error }
export-no-mincho = No Mincho (serif) font for body text was found
export-no-gothic = No Gothic (sans-serif) font for headings was found
# Names of the two renditions written into the EPUB (a reader may show them when choosing one)
rendition-layout = Author's layout
rendition-reflow = Reflowable

## Connecting AI (listening failed)
connect-pipe-in-use = A pipe with the same name already exists (Lenpitsu may be running twice)
connect-port-in-use = Port { $port } is used by another program

## Document format settings

cmd-layout-document_format = Document format
    .icon = Df
    .tip = Choose how this document is saved (both renditions, or reflowable only) and the language of the document
    .aliases = Reflow|Reflowable|Fixed layout|Save format|Document language|Set proofing language|リフロー
doc-settings-title = Document settings
doc-settings-page = Paper and margins
doc-settings-form = Saved form and language
doc-settings-meta = Title and author
doc-settings-apply = Apply
doc-settings-cancel = Cancel
doc-settings-note = Goes into the file the next time you save
doc-settings-saved-form = Saved form
doc-settings-fixed = Fixed
    .note = Keeps the page design. The reflowable version is included too
doc-settings-reflow = Reflowable
    .note = The text flows to fit the reader’s screen. The page design is not included
doc-settings-language = Document language
doc-settings-language-note = E-book readers use it for reading aloud and choosing glyphs. The display language does not change.
doc-settings-other-language = Another language…
doc-settings-language-tag = Language tag
doc-settings-bad-tag = This is not a language tag (examples: fr, pt-BR)
doc-settings-doc-title = Title
    .note = If this is empty, the file name is used as the title.
doc-settings-author = Author
    .note = Also goes into exported EPUB, docx and PDF files. You can leave it empty.
dialog-close = Close

## Paper and margins

page-paper = Paper
page-paper-item = { $name } ({ $width } × { $height } mm)
page-paper-custom = Custom size
page-portrait = Portrait
page-landscape = Landscape
page-margins = Margins
page-top = Top
page-bottom = Bottom
page-left = Left
page-right = Right
page-capacity = { $chars } characters × { $lines } lines
page-paper-size = Paper size
page-size = { $name } { $side }, { $width } × { $height } mm
page-reset = Back to default
page-now-landscape = The paper is now landscape
page-now-portrait = The paper is now portrait
