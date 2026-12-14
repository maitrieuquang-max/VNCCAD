# CADCraft and AI agents (MCP)

CADCraft speaks the [Model Context Protocol](https://modelcontextprotocol.io) over stdio.

## Start it

VNCCad (Windows): **Tools > Kết nối Claude… > Cài vào Claude Desktop** adds the server to Claude
Desktop in one click (or run `vnccad-cli mcp install`; `--print` only shows the entry and the
Claude Code command). Then **Cho Claude điều khiển VNCCad** lets Claude draw in the open window.
A Vietnamese guide is in [huong-dan-claude.md](huong-dan-claude.md).

```sh
# What Claude Desktop runs: the window the user shared, else a hidden session.
vnccad-cli mcp --auto

# Headless: an in-process drawing session, no window.
vnccad-cli mcp

# Bridged to a given port (the token is read from the link file):
VNCCad --control 7979 &
vnccad-cli mcp --connect 127.0.0.1:7979
```

Example client configuration (Claude Desktop):

```json
{ "mcpServers": { "vnccad": { "command": "C:\\VNCCad\\vnccad-cli.exe", "args": ["mcp", "--auto"] } } }
```

Claude Code: `claude mcp add vnccad -- "C:\VNCCad\vnccad-cli.exe" mcp --auto`.

## Tools

| Tool | What it does |
|---|---|
| `command_line {text}` | Type at the command line exactly like a person: `line 0,0 @10,0 @0,5 c`, `circle 5,2 1`, `offset 0.5`, `zoom e`. Spaces act as Enter; empty text is Enter. Returns the new prompt, keywords and output. |
| `script {text}` | A multi-line script (like `.scr` files). |
| `execute {command, params}` | Any command with JSON parameters, never a dialog. `list_commands` shows ids and parameter docs. |
| `list_commands {filter?}` | The command catalog. |
| `inspect_drawing {entities?, limit?}` | Counts, extents, layers, styles, blocks, layouts, selection, undo history and entities. |
| `query_entities {type?, layer?, window?}` | Filtered entities with handles and geometry. |
| `render {width?, height?, fit?}` | A PNG image of the drawing. |
| `new_drawing {metric?}`, `open {path}`, `save {path?}`, `cancel` | Files and Escape. `save` writes .dwg, .dxf, .pdf, .svg or .png by extension. |
| `connection` | Whether calls go to the shared VNCCad window or a hidden session. |
| `screenshot`, `ui_inspect`, `ui_click {x, y}` | Only when connected to the app. |

Resources: `cadcraft://drawing` (inspect JSON) and `cadcraft://commands` (catalog).

Prompts (VNCCad): `trac_doc` (longitudinal profile from a stake table), `trac_ngang` (cross
sections and cut/fill table), `ban_ve_ky_thuat` (an engineering drawing from a description).

## A typical session

1. `command_line {"text": "rectang 0,0 100,60"}`
2. `execute {"command": "circle", "params": {"center": [10, 10], "radius": 4}}`
3. `command_line {"text": "dimlinear 0,0 100,0 50,-8"}`
4. `inspect_drawing {}` — verify counts and geometry.
5. `render {}` — look at it.

The end-to-end test in `crates/mcp/src/tests.rs` runs a session like this and checks the result
only through MCP.
