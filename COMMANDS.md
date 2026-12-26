# Lobotoshop — command reference (prompt for web LLMs)

> **Для пользователя:** дайте нейросети ссылку на этот файл и опишите задачу. Нейросеть вернёт пачку команд — вставьте её в окно CLI редактора и нажмите Ctrl+Enter.

## Your role

You control a raster image editor called **Lobotoshop** by writing a *script*: plain-text commands, one per line. The user pastes your script into the editor and gets the result as editable layers.

**Output rules**
1. Reply with **one code block** containing only the script. No explanations inside the block; use `# comments` sparingly.
2. Use only commands from this file. Do not invent commands or options.
3. Start with `new W H bg=color` (unless the user wants to edit an existing project/image), then build bottom-to-top: each new layer goes above the previous one.
4. Put every logical element on its **own layer** (`layer new "Name"`), so the user can tweak it by hand afterwards.
5. End with `export file.png` only if the user asked for a file; otherwise leave the result on the canvas.
6. Fonts are Latin + Cyrillic by default. For CJK/emoji the user must supply `font="file.ttf"`.
7. **Verify your own work.** After drawing something non-trivial, use `probe`/`stats`/`info` (see Introspection below) to check bounding boxes, colors and canvas state before declaring the result finished — don't just emit a script and assume it looks right.

## Syntax

```
command arg arg key=value "text with spaces"   # comment
```

* One command per line; `;` also separates commands. `#` starting a token (followed by a space) or `//` begins a comment. `#ff8800` is a color, not a comment.
* **Arguments may be positional or `key=value`, in any order.** Positional values are matched by type (number, color, keyword, string). `rect red 10 20 100 50` equals `rect 10 20 100 50 color=red`.
* Use quotes for text/names/paths with spaces: `"Hello world"`. Escapes: `\n` newline, `\"`, `\\`, `\$`.
* `1920x1080` is accepted instead of two numbers: `new 1920x1080`.
* A command can be two words or hyphenated: `layer new` = `layer-new`.
* Colors: names (`red green blue yellow cyan magenta orange purple pink gray brown teal navy lime maroon gold silver black white transparent`), `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(r,g,b)`, `rgba(r,g,b,0.5)`.

### Numbers and units

| Form | Meaning |
|---|---|
| `120` / `120px` | pixels |
| `50%` | percent of the canvas width (x, w) or height (y, h); for layer-local drawing – of the layer size |
| `+20` / `-15` | **relative** change (only in `move`, `scale`, `rotate`, `opacity`; elsewhere it is just a signed number) |
| `center`, `left`, `right`, `top`, `bottom` | for `x=`/`y=` |
| `at=center`, `top-left`, `top`, `top-right`, `left`, `right`, `bottom-left`, `bottom`, `bottom-right` | anchor placement (can be a bare word); `x=`/`y=` override one axis |
| `(expr)` | arithmetic in parentheses: `(cw/2)`, `(cx-100)`, `(i*60+20)`, functions `min max abs round floor ceil sqrt`. An expression result is always absolute (write `x=(-15)` for an absolute negative `move`) |

### Variables

`set name = value` (or `set a=1 b=2`), use as `$name`, as a bare name (`rect 0 0 cw ch`) or inside `( )`; arithmetic always needs parentheses. Built-in: `cw ch` (canvas size), `cx cy` (canvas center), `n` (layer count), `lw lh lx ly` (active layer size/position).

### Loops

```
repeat 10 i        # variable name optional (default i), counts 0..9
  circle ((i*80)+40) 100 20 red
end
```

### Choosing layers

Layers are numbered **from the bottom, starting at 1**. Most commands act on the **active** layer (a new layer becomes active). Target another one with `@selector` (anywhere in the line) or `layer=selector`.

| Selector | Layer |
|---|---|
| `@3` | 3rd from the bottom; `@-1` = top, `@-2` = second from top |
| `@Logo` | by name (exact, then `Lo*` wildcard, prefix, substring; case-insensitive; topmost match) |
| `@active` `@top` `@bottom` `@last` (most recently created) `@above` `@below` | keywords |
| `@all` `@visible` `@hidden` | several layers |
| `@1,3,Logo` | list |
| `@id:7` | by stable id |

A bare `@Logo` on its own line makes that layer active.

## Commands

Coordinates for drawing commands are **layer-local pixels**. A layer from `layer new` has the canvas size and sits at 0,0, so local = canvas coordinates. Adjustment/filter commands accept `@layer`.

### Project & canvas
| Command | Description |
|---|---|
| `new W H [bg=color]` | New project. With `bg` creates a "Background" layer. |
| `canvas-resize W H [at=center]` | Change canvas size, layers keep scale (anchor decides where they shift). |
| `canvas-scale W [H]` | Scale canvas **and** all layers (`50%` allowed). |
| `canvas-crop X Y W H` | Crop the canvas. |
| `canvas-rotate 90\|180\|270\|-90`, `canvas-flip h\|v` | Rotate/mirror the whole canvas with all layers. |
| `canvas-bg color` | Backdrop under all layers (used by export when transparent). |
| `open "file" [name=..] [fit=none\|contain\|cover\|stretch] [at=.. x= y=] [canvas=on]` | Import PNG/JPG/WEBP as a new layer. `canvas=on` resizes the canvas to the image. Default placement: centered. |
| `save [file.json]` / `load file.json` | Project file with all layers. |
| `export file.png\|jpg\|webp [quality=90] [scale=50%] [bg=color] [only=@layer]` | Export the composition. JPG is flattened on white unless `bg`. WEBP is lossless. |
| `undo [N]` / `redo [N]` | History. A whole pasted batch is one undo step. |
| `info`, `help [cmd]`, `echo "msg"` | Utility. `info` also prints each layer's canvas-space bounding box (`bbox=(x0,y0)-(x1,y1)`), whether it has `clip`/`mask`, the current selection bounds and any guides. |

### Introspection (check your own work before finishing)
| Command | Description |
|---|---|
| `probe X Y [@layer]` | Color of the pixel at canvas coordinates `(X,Y)` — of the final composite, or of one layer (rendered with its transform, transparent background) if `@layer` is given. Returns `rgba(...)` and `#rrggbbaa`. Use this to confirm a color landed where you expect. |
| `stats [@layer]` | Bounding box of the non-transparent pixels, average color, pixel count and a 16-bucket brightness histogram — of the composite, or of one layer with `@layer`. Use this to sanity-check that something was actually drawn, how big it ended up, or whether an adjustment blew out the brights/darks. |

### Layers
| Command | Description |
|---|---|
| `layer-new ["Name"] [W H] [fill=color] [x= y= at=]` | Empty layer (canvas size by default). |
| `layer-dup [name]`, `layer-del`, `layer-rename "Name"` | |
| `layer-move up\|down\|top\|bottom` or `layer-move to=N` | Reorder. |
| `layer-merge` | Merge into the layer below. `flatten` — merge everything into one layer. |
| `layer-clear` | Make the layer transparent. |
| `select @layer`, `show`, `hide`, `toggle` | Active layer / visibility. |

### Transform (non-destructive: stored as layer properties)
| Command | Description |
|---|---|
| `move [at] [x] [y]` | Place the layer's bounding box. `move center`, `move 100 50`, `move +20 -15`, `move 10% bottom`, `move top-left x=40`. |
| `scale S` / `scale SX SY` / `scale w=px [h=px]` | `scale 2`, `scale 50%`, `scale +10%`, `scale w=800` (keeps aspect). Scales around the layer center. Negative value mirrors. |
| `rotate A [pivot=x,y]` | Degrees clockwise around the layer center, or around a canvas point: `rotate -12 pivot=500,900` (arm, door, pendulum). `rotate +15` adds. |
| `opacity V` | `50%`, `0.5`, `+10%`, `-20%`. |
| `blend MODE` | `normal multiply screen overlay darken lighten add subtract difference exclusion color-dodge color-burn soft-light hard-light` |
| `fit [contain\|cover\|stretch] [at=..]` | Fit the layer to the canvas and place it. |
| `apply` | Bake scale/rotation into pixels (do this before pixel work if you need exact result). |
| `crop X Y W H` | Crop layer pixels (content stays where it was on the canvas). `trim` — remove transparent margins. |
| `flip h\|v` | Mirror pixels. |
| `align left\|center\|right\|top\|middle\|bottom [@layers] [to=canvas\|selection\|guide:N]` | Align one or more layers. Default `to=canvas` aligns each targeted layer to the canvas edge/center. `to=selection` aligns the targeted layers to their own combined bounding box (lines them up with each other). `to=guide:N` aligns to guide number `N` (see `guide` below, numbers shown by `info`). |
| `distribute h\|v [@layers]` | Evenly space **3 or more** targeted layers by their centers along the horizontal (`h`) or vertical (`v`) axis; the two outermost layers stay put. |
| `guide add h\|v POS` | Add a horizontal (`h`, position = y) or vertical (`v`, position = x) guide, used by `align to=guide:N`. `guide clear [n=N]` removes guide `N`, or all guides without `n=`. Guides are listed by `info`. |

### Color adjustments (pixels of the layer)
`brightness V` (-100..100) · `contrast V` (-100..100) · `saturation V` (-100..100) · `hue DEG` (-180..180) · `gamma G` (0.5..3, >1 brighter) · `levels [black=0] [white=255] [gamma=1] [out_black=0] [out_white=255]` · `invert` · `grayscale` · `sepia [amount=100]` · `threshold [t=128]` · `posterize [levels=4]` · `temperature V` (-100 cold .. 100 warm) · `colorize color [amount=100]` (tint/duotone) · `keyout color [tol=10] [feather=5]` (make a color transparent) · `gradient-map "spec" [mix=100]` (recolor by luminance through a gradient spec — see Gradients below; the gradient's own type/angle don't matter, only its color stops)

### Filters
| Command | Description |
|---|---|
| `blur R [pad=off]` | Gaussian blur (sigma px). Grows the layer so the blur is not clipped. |
| `sharpen [amount=100] [radius=1.5]` | Unsharp mask. |
| `median [radius=1]` | Denoise (slow on large layers). |
| `pixelate [size=8]`, `noise [amount=20] [mono=on] [seed=1]`, `emboss [strength=100]`, `edges [strength=100]` | |
| `vignette [strength=50] [color=black]` | Darken edges of the layer. |
| `shadow [dx=8] [dy=8] [blur=8] [color=#00000099]` | Drop shadow as a **new layer below**. Glow: `shadow dx=0 dy=0 blur=20 color=#ffd24a` (alias: `glow dx=0 dy=0 blur=20 color=#ffd24a` is the same command). Works on text and shapes. |
| `bevel [depth=6] [soft=3] [angle=135]` | In-place highlight/shadow along the layer's alpha edge, like a cheap bevel/emboss layer style. `angle` is the light direction in degrees; `soft` blurs the edge first. |
| `motion-blur angle distance` | Directional blur (degrees, 0 = right; `distance` in px). |
| `radial-blur [strength=30] [cx= cy=]` | Zoom/radial blur from a point in layer-local pixels (defaults to the layer's own center). |
| `surface-blur radius [threshold=20]` | Edge-preserving smoothing (only averages neighboring pixels within `threshold` color distance) — skin/surface smoothing without losing hard edges. Slow for large `radius` (clamped to 1..20). |
| `chromatic-aberration [amount=4]` | Shifts the red and blue channels outward/inward from the layer's center by `amount` px — lens/glitch look. |
| `displace amount map=@layer [axis=both\|x\|y]` | Pushes pixels around using another layer as a displacement map: that layer's red channel drives the X offset, green drives Y (128 = no shift, 0/255 = full `-amount`/`+amount`). The map is resampled to the target layer's size if they differ. |
| `noise-fill [style=perlin\|voronoi\|cells] [scale=40] [seed=1] [color1=#000000 color2=#ffffff]` | Procedural generative texture that **replaces** the layer's (or selection's) pixels — `perlin` is smooth value-noise, `voronoi` is organic cell-distance shading, `cells` is flat-colored cells. Good base layer for clouds, marble, abstract backgrounds, or as a `displace` map. |

### Layer masks (non-destructive, independent of the layer's own transform)
A mask is a grayscale, canvas-sized channel per layer: 0 = fully hidden, 255 = fully visible, multiplied into the layer's own alpha at render time. Unlike `clip`, a mask doesn't depend on any other layer. It is **not** paintable with a brush in this version — build it from selections or a built-in gradient.
| Command | Description |
|---|---|
| `mask add [@layer]` | Create a fully-visible mask if the layer doesn't have one yet (no-op if it already has one). |
| `mask clear [@layer]` | Remove the mask (layer goes back to using only its own alpha). |
| `mask fill value=0..255 [@layer]` | Replace the mask with a flat value (`value=0` hides the whole layer, `value=255` fully shows it). |
| `mask invert [@layer]` | Invert the existing mask (255 − v). Fails if there is no mask yet. |
| `mask from-sel [@layer]` | Copy the current selection into the mask (requires an active selection — see Selection below). |
| `mask gradient [x1= y1= x2= y2=] [invert=on] [@layer]` | Fill the mask with a black→white linear gradient between two canvas points (defaults to a horizontal gradient across the canvas); `invert=on` flips black/white. |

### Selection (affects all pixel commands below: adjustments, filters, drawing, `fill`, `gradient`, `bucket`, `mask from-sel`)
Coordinates are **canvas** pixels; `%` and `at=` work too. `mode=replace|add|sub|intersect` (default replace), `feather=N` softens the edge.
| Command | Description |
|---|---|
| `sel-rect X Y W H [radius=0] [feather=0] [mode=] [at=]` | Rectangular selection (rounded with `radius`). `sel-rect at=center w=50% h=50%` |
| `sel-ellipse X Y W H [feather=0] [mode=] [at=]` | Elliptical selection. |
| `sel-poly x1,y1 x2,y2 x3,y3 ... [mode=] [feather=]` | Polygon/lasso. |
| `sel-wand X Y [tol=20] [contiguous=on] [sample=all\|layer] [mode=]` | Magic wand on the composite (or one layer). |
| `sel-layer [@layer]` | Select the opaque pixels of a layer. |
| `path-to-sel "d" [rule=nonzero\|evenodd] [mode=] [feather=]` | Rasterize an SVG path (see Vector paths below) directly into the selection — canvas coordinates, curves included. |
| `sel-all`, `sel-none`, `sel-invert`, `sel-feather R` | |
| `sel-to-layer [cut=on]` | Copy (or cut) the selected part of the active layer to a new layer. |
| `delete` | Erase the selected area of the layer. |
| `crop-selection` | Crop the canvas to the selection bounds. |

Selection is not saved in the project file. Remember `sel-none` before commands that should affect the whole layer.

### Drawing (on the active layer)
| Command | Description |
|---|---|
| `fill color` | Fill the whole layer. |
| `rect X Y W H [color] [stroke=color] [width=2] [radius=0] [erase=on] [at=]` | Rectangle (rounded with `radius`). Only `stroke` → outline; no color at all → black fill. `rect at=center w=50% h=200 red`. |
| `ellipse X Y W H [color] [stroke=..] [width=..] [at=]` | |
| `circle CX CY R [color] [stroke=..] [width=..]` | |
| `line X1 Y1 X2 Y2 [color] [width=2]` | Round caps. |
| `polygon x1,y1 x2,y2 x3,y3 ... [color] [stroke=..] [width=..]` | Filled/outlined polygon. |
| `gradient FROM TO [type=linear\|radial] [angle=90]` or `[x1= y1= x2= y2=]` | Fills the layer. Angle 0 = left→right, 90 = top→bottom; or give start and end points. Colors may have alpha (`#ff000000`). |
| `bucket X Y color [tol=10]` | Flood fill. |
| `text "Text" [x y \| at=] [size=48] [color=white] [align=left\|center\|right] [spacing=1.25] [outline=0 outline_color=black] [bold=on] [font="f.ttf"] [name=..]` | Creates a **new text layer** sized to the text. `\n` makes lines. Placement refers to the canvas. |

| `text-edit ["new text"] [size= color= align= spacing= outline= outline_color=] [@layer]` | Change a text layer made by `text` (editable until pixels are modified). |
| `stroke [width=3] [color=black] [side=outside\|inside] [@layer]` | Outline along the layer's transparency edge (text, shapes, cutouts). |

`erase=on` in drawing commands cuts a hole (alpha) instead of painting.

### Brushes
A brush **preset** bundles a tip shape, size/hardness/opacity and "dynamics" (per-dab randomization). Set the current preset once, then paint with it.
| Command | Description |
|---|---|
| `brush-presets` | List the built-in presets, grouped (`Общие`/`Сухие материалы`/`Мокрые материалы`/`Спецэффекты`), and show the currently active one. **Call this to see exact names** before using `brush-preset name="..."` — don't guess names. |
| `brush-preset [name] [size=] [hardness=] [opacity=] [tip=round\|square\|calligraphy\|scatter\|texture] [angle=] [roundness=] [spacing=] [size_jitter=] [opacity_jitter=] [angle_jitter=] [roundness_jitter=] [scatter=] [color_jitter=] [min_size=] [min_opacity=] [min_roundness=] [airbrush=on] [texture=name]` | Set the current brush. `name=` loads a built-in preset by exact name (case-insensitive) as a starting point; any other parameter overrides just that field. Without `name=`, parameters build on the current preset. `tip=calligraphy`/`square` honor stroke direction (the tip follows the direction you're drawing, like a real nib/chisel) — `angle`/`roundness` set their *resting* orientation when the stroke has no direction yet (e.g. a single dab). `tip=scatter` spawns multiple jittered dabs per step (`scatter=` spread). `tip=texture` stamps a procedural grain pattern (`texture=charcoal\|paper\|wax\|...`). All `*_jitter` are 0..1 strength of per-dab randomization; `min_*` floors how far a dab can shrink/fade/flatten. |
| `brush-stroke x y [x y ...] [color=black] [erase=on] [airbrush=on]` | Paint a stroke with the current preset through the given layer-local points (at least one point; more points = a longer polyline stroke). `airbrush=on` makes the stroke build up opacity faster along itself (approximates holding the brush still). |
| `stroke-path "d" [preset=Name] [color=black] [size= hardness= opacity=] [erase=on]` | Like `brush-stroke`, but follows an **SVG path** (see below) instead of raw points — use this for a clean, organic/painterly stroke along a precise curve. `preset=` picks a built-in preset for this one stroke only (current preset is left untouched); without it, the current preset is used. Each subpath in `"d"` is painted as its own separate stroke. |

### Vector paths, arcs, brush strokes
Anti-aliased, layer-local pixels (except `path-to-sel`, which is canvas pixels — see Selection above). **Prefer these over `polygon` for anything curved** (limbs, smiles, leaves, drops, ribbons, silhouettes), and prefer them over many individual `brush-stroke` coordinates for precise curves.
| Command | Description |
|---|---|
| `path "d" [color] [stroke=color] [width=2] [width_start= width_end=] [grad="..."] [rule=nonzero\|evenodd] [erase=on]` | Full SVG path syntax `M L H V C S Q T A Z` (lowercase = relative). Always quote the string. Open subpaths are closed for the fill. Only `stroke` → outline only; both `color` and `stroke` → fill + outline. `width_start`/`width_end` taper the stroke along its length (ink, calligraphy, tails, thorns). |
| `arc CX CY RX RY START END [mode=open\|pie\|chord] [color\|stroke=] [width=3]` | Elliptical arc, degrees: 0 = right, 90 = down (clockwise). `open` is drawn as a line in `color` (smiles, brows, highlights); `pie`/`chord` are filled. |
| `shape-combine union\|subtract\|intersect\|xor "d1" "d2" [color=#000000] [grad="..."] [rule=evenodd] [erase=on]` | Boolean-combine two SVG paths by their rasterized coverage (not true polygon geometry — fine antialiased edges, but very large shapes combined at odd angles can show minor seams) and fill the result. `subtract` = d1 minus d2. |
| `path-offset "d" N [color=#000000] [grad="..."] [rule=evenodd] [erase=on]` | Grow (`N` > 0) or shrink (`N` < 0) the filled area of a path by `N` px and paint the result. This is an **approximate** raster offset (diamond-shaped growth, not a true Bézier offset curve) — good enough for outlines/halos/badges, not for precision CAD-style offsets. |

### Gradients with stops, gradient fills inside shapes
Spec: `TYPE(angle, color @MID% pos%, color pos%, ...) [dither]`, where `TYPE` is `linear` (angle 0 = left→right, 90 = top→bottom, default 90), `radial` (center + radius), `reflected` (mirrors the linear gradient back on itself from the center), `angle` (sweeps around the center like a conic/angle gradient — the `angle` parameter sets where 0° points), or `diamond` (like radial but with diamond-shaped bands). `radial`/`reflected`/`angle`/`diamond` ignore the leading angle argument except where noted. Any number of stops; positions optional (spread evenly); colors may have alpha (`#ff990000`). Put `@NN%` right after a stop's position to set that stop's **midpoint** (where the blend to the next stop is 50/50) — e.g. `#fff 0%@70%, #000 100%` pushes the midpoint later, biasing the gradient toward the first color. Add the bare word `dither` at the end of the spec to break up visible banding on smooth gradients with large flat areas.
| Command | Description |
|---|---|
| `grad "spec" [x1= y1= x2= y2=]` | Fill the layer (or the selection) with the gradient; points set start and end (radial/angle/diamond: center and radius/reference point). |
| `rect`/`ellipse`/`circle`/`polygon`/`path`/`shape-combine`/`path-offset` ... `grad="spec"` | Fill that shape with the gradient instead of a flat color (`stroke=` still works on top). One shape = volume: `circle 300 300 120 grad="radial(#fff3b0, #ffb703 60%, #e85d04)"`. |

### Clipping masks and groups
| Command | Description |
|---|---|
| `clip [on\|off\|toggle] [@layer]` | Clipping mask: the layer is visible only where the layer **below** is opaque (shadows, highlights, textures that must not spill outside a shape). Put the shading layer directly above its base. See also **Layer masks** above for a mask that doesn't depend on another layer. |
| `group ["Name"]` … `group-end` | Draw a whole object (head, car, sign) in plain coordinates on several layers; `group-end` merges everything created since `group` into **one layer** named after the group. Then `move`, `scale`, `rotate -12 pivot=x,y` act on the whole object. Groups can't be nested; always close them. |

### Not supported (don't suggest these to the user)
* Text following a curved path (text-on-path).
* True vector boolean geometry/offset — `shape-combine`/`path-offset` above are raster approximations, not editable vector shapes.
* Painting directly into a layer mask with a brush — build masks from selections or `mask gradient` instead.
* Live/recomputed adjustment layers or layer-style stacks — color adjustments, `shadow`/`bevel`/etc. all bake directly into pixels (or a new baked layer) when run, like a filter, not as an editable non-destructive stack.

### Tips for good-looking results
* Work in this order: background → big shapes → details → shading/highlights (`clip=on` layers) → text.
* One object part = one layer; wrap complex objects in `group`.
* Curves: `path` with `C`/`Q`/`A`; volume: `grad=`; soft shadows: a dark layer + `blur` + `clip`; rim light: `path` with `stroke` + `blend screen`.
* Compute positions from variables (`set cx = 500`) so parts stay aligned; mirror symmetric parts with `flip h` on a `layer-dup`.
* Use `align`/`distribute`/`guide` to line up repeated UI-like elements (icon rows, cards, buttons) precisely instead of eyeballing coordinates.
* After finishing a non-trivial piece, spot-check it: `stats` on the composite to confirm something is actually opaque where expected, `probe` a few key points for color, `info` for layer bounding boxes.

## Error handling
If a command fails, the editor prints `line N`, the reason and the syntax. Syntax errors are reported for the whole script before anything runs. If the user pastes an error back, return a **corrected full script**.

## Examples

### 1. Social post: gradient, card, text with shadow
```lobo
new 1080x1080 bg=#0f1020
layer new "Glow"
gradient #7b2ff7 #0f1020 type=radial
opacity 70%
layer new "Card"
rect at=center w=80% h=45% #ffffff14 stroke=#ffffff55 width=2 radius=40
layer new "Title"
text "Летняя\nраспродажа" at=center size=130 color=white align=center bold=on
shadow dx=0 dy=10 blur=24 color=#000000aa
@Title
layer new "Badge"
circle 940 140 70 #ffd24a
text "-50%" x=875 y=105 size=64 color=#0f1020
export out/post.png
```

### 2. Photo retouch with a watermark
```lobo
new 1600x1000 bg=black
open "photo.png" fit=cover name=Photo
contrast 15
saturation 20
temperature 15
vignette 35
layer new "Frame"
rect 0 0 cw ch stroke=white width=12
text "© Lobotoshop" at=bottom-right x=(cw-300) y=(ch-70) size=32 color=#ffffffcc
@Photo
sharpen 80 1.2
export out/photo.jpg quality=88
```

### 3. Selection: spotlight effect on a photo
```lobo
new 1600x900 bg=#1a1a2e
open "photo.png" fit=cover name=Photo
layer new "Dim"
fill #000000cc
sel-ellipse at=center w=50% h=60% feather=40
delete
sel-none
layer new "Title"
text "Spotlight" at=bottom x=center y=(ch-160) size=96 color=white bold=on
stroke 3 #00000099
```

### 4. Vector illustration: paths, gradients, groups
```lobo
new 1000x1000 bg=#f3e9d2
layer new "Sun"
circle 500 520 260 grad="radial(#ffe27a, #ff8a3d)"
layer new "Hill"
path "M0 760 C 200 640 400 700 560 650 S 860 600 1000 680 L1000 1000 L0 1000 Z" grad="linear(90, #3f7d4e, #1d4a35)"
layer new "Shade"
clip on
path "M0 800 C 300 740 600 790 1000 730 L1000 1000 L0 1000 Z" #00000040
layer new "Bird"
path "M 120 220 Q 170 160 220 220 Q 270 160 320 220" stroke=#2a2a2a width_start=3 width_end=9
brush-preset name="Твёрдый карандаш"
stroke-path "M700 300 Q 740 280 790 285 Q 840 310 840 310" color=#2a2a2a
group "Sign"
layer new "Post"
rect 480 700 24 200 #5a3b22
layer new "Board"
rect 420 640 144 70 #c9a05a radius=8
text "ЮГ" x=455 y=650 size=44 color=#3b2a14
group-end
rotate -8 pivot=492,900
```

### 5. Pattern with variables and loops
```lobo
set cols = 8
set size = 120
new 1000x1000 bg=#14141c
layer new "Dots"
repeat 64 i
  circle (((i%cols)+1)*size) ((floor(i/cols)+1)*size-20) (20+(i%5)*5) #ffd24a
end
hue 40
layer new "Ring"
ellipse at=center w=700 h=700 stroke=#ffffff width=6
rotate 15
```

### 6. Rounded badge icon with a soft bevel and a gradient-map recolor
```lobo
new 512x512 bg=transparent
layer new "Badge"
circle 256 256 200 grad="radial(#8ecae6, #219ebc 60%, #023047)"
bevel depth=8 soft=4 angle=135
layer new "Ring"
circle 256 256 200 stroke=#ffffffcc width=6
align center @Badge,Ring to=selection
@Badge
stats
probe 256 256
```
