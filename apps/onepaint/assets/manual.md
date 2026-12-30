# onepaint manual

## Overview
onepaint is a painting app for drawing with a pen, a mouse or a touch screen. It paints in layers, mixes colour like real paint, and opens and saves Photoshop files as well as its own.

This manual walks through the app area by area. For a list of every shortcut, open **Help ▸ Shortcuts & gestures** (or press `?`). To find any tool or command by name, press `Ctrl+K` (`⌘K` on a Mac) for the **command palette**: type a few letters, move with the arrow keys and press `Enter` to run it.

## The workspace
The window has four parts:

- **The header** across the top. Its first row holds the menus (File, Edit, View, Image, Layer, Select, Adjust, Help), the drawing's name, and buttons for **Brushes**, **Brush settings**, **Guides** and **Layers**. Drag empty space in this row to move the window; double-click it to maximise.
- **The options row** under the menus. It always starts with your colours. For brushes it shows the brush, its angle, the stabilizer and the pressure switches; then come the current tool's own options, and the zoom menu at the far right. If the row is too long for the window, scroll it sideways with the mouse wheel.
- **The tool rail** down the left edge, with every tool as a button. Drag its grip to float it, double-click the grip to turn a floating bar sideways, and drop it at either edge to dock it again.
- **The panels** on the right: Layers is open by default, with Properties below it. Any panel can float, dock on either side, stack or sit in tabs; drag it by its title. **View ▸ Panels** opens and closes them, and **View ▸ Workspace ▸ Reset panel layout** puts everything back.

The size and opacity sliders sit beside the rail. **View ▸ Workspace** moves them to another edge, lets them float, or puts them on the tool rail.

Press `Tab` for **Zen mode**, which hides everything but the canvas. Press it again to bring the workspace back.

In a narrow window the menus fold into a single **Menu**, the zoom moves to the status bar, and the tools become a strip along the bottom.

## Canvas and navigation
- **Pan:** hold `Space` and drag, drag with the middle mouse button, use the Pan tool (`H`), or scroll with two fingers.
- **Zoom:** `Ctrl` + mouse wheel (anywhere in the window), `=` and `-` (with or without `Ctrl`, so a tablet's zoom keys work), pinch with two fingers, or the zoom menu at the end of the options row. `0` fits the drawing to the window and `1` shows it at 100%.
- **Rotate:** hold `R` and drag, use `Ctrl+[` and `Ctrl+]` for 15° steps, or twist two fingers. `5` straightens the canvas.
- **Scrollbars** appear when the drawing runs past the window. Drag them to pan or click the track to jump a page. Turn them off in **View ▸ Guides ▸ Scrollbars**.

## Tools
Every tool has a button on the rail; its options appear in the options row. The tools sit in short groups: paint, move and liquify, vector and text, layout, selection, and the canvas. Drag the rail's edge for more or fewer columns; double-click it to go back to two.

On a **vector layer** the rail shows the vector tools instead, under a small VECTOR heading. See *Shapes, pens and paths*.

- **Brush** (`B`) paints with the current brush. Click the Brush button again to open the brush library.
- **Eraser** (`E`) erases with eraser brushes, or with any brush when you pick **All brushes** in its library.
- **Fill** (`G`) fills the area of similar colour you click. **Tolerance** sets how similar; **Grow** spreads the fill a few pixels under line art. **Wash** turns the fill into a watercolour wash that spreads and dries.
- **Eyedropper** (`I`) picks a colour from what you see. With any tool, `Alt`-click does the same, and on a touch screen you can touch and hold.
- **Move** (`V`, or `Ctrl/⌘+T`) moves, scales and rotates the layer or the selection. Use the options row to flip, rotate in steps, **Distort** the corners or **Warp** a grid, then **Apply** (or press `Enter`) or **Cancel** (`Esc`).
- **Smudge** (`S`) drags paint around with the current brush's shape.
- **Mixer** (`Shift+B`) mixes the paint on the brush with the paint on the canvas. See *Wet media and paper*.
- **Gradient** fills with a gradient as you drag, either into the pixels or as a live gradient fill layer.
- **Liquify** pushes, twirls, pinches or expands the picture, or reconstructs it back.
- **Text** (`T`), **Pen** (`P`), **Shape** (`U`) and **Panel** have sections of their own below.
- **Pan** (`H`) moves the view. **Zoom** shares its button: click to zoom in, `Alt`-click to zoom out, or drag right and left.
- **Selection tools:** rectangle (`M`), ellipse, lasso (`L`), polygon and magic wand (`W`). See *Selections and transform*.

The rail also has **Undo** and **Redo** (when the side sliders are off), **Clear layer** and **Zen mode**.

## Brushes
Open the library with the **Brushes** button or by clicking the brush name in the options row. Brushes are grouped by kind; type in the search box to find one by name.

- `[` and `]` make the brush smaller and larger; `{` and `}` turn its tip by 15°. The **Angle** dial in the options row does the same.
- The **Stabilizer** smooths your line like a pulled string. Its amount sets how far behind the line follows; 0 turns it off.
- **Pressure ▸ Size** and **Opacity** make pen pressure change size or opacity for every brush, whatever the brush's own settings.
- `F` turns on **fill mode**: each stroke fills its own outline.
- Hold the pen still at the end of a stroke to straighten it into a line, ellipse or polygon (**QuickShape**).
- `Shift`+click draws a straight line from where the last brush or eraser stroke ended; `Shift`+click again to chain the next line from there. Keep the button down and drag to aim the end. Each line is one undo step, drawn with the current brush and the pressure of the click, without smoothing or taper. It works with dry brushes and the eraser.
- **Drawing sounds** play the sound of the real tool while you draw with pencils, charcoal and chalks, ink nibs, markers and airbrushes. They are off until you turn on **Settings ▸ Brush ▸ Drawing sounds**, which also has the volume.

**Brush settings** opens the brush studio, with every setting of the current brush, a live preview stroke and a pad to try it on. Save your changes, or save them as a new brush. You can import `.abr`, Procreate `.brush` and `.brushset`, and `.happybrush` files from the library.

## Colour
The colours sit at the start of the options row: click the large swatch to open the colour picker; click the small one, or press `X`, to swap foreground and background; press `D` for black and white.

The colour picker also holds **palettes**. Add the current colour to a palette, make new palettes, import `.swatches`, `.aco`, `.ase` and `.gpl` files, or build a palette from the colours in the drawing or in an image.

`Alt+Backspace` fills the selection (or the layer) with the foreground colour, and `Ctrl+Backspace` with the background colour.

## Several drawings at once
New and opened drawings open in tabs above the canvas. Switch with `Ctrl+Alt+←` and `Ctrl+Alt+→`, or click a tab. Closing a drawing with unsaved changes asks first. **File ▸ Save drawings as book** keeps all open drawings together in one file.

## Layers
The Layers panel lists the drawing's layers, top first.

- Add a layer or a group with the buttons at the top, or from the **Layer** menu.
- Drag layers to reorder them or to move them into and out of groups.
- Click the eye to hide a layer. The panel also sets each layer's **opacity**, **blend mode** and colour label.
- **Duplicate**, **Merge down**, **Clear** and **Delete** sit under the list.
- **Layer ▸ Group** puts the layer in a new group; **Ungroup** lifts a group's layers out again.
- **Image ▸ Merge visible to a new layer** copies what you see onto a new layer; **Flatten image** merges everything into one.
- **Alpha lock** keeps painting inside what is already on the layer; **Lock** stops all changes.
- `Ctrl`-click layers to pick several, then use **Align & distribute** (View ▸ Panels) to line them up.

Groups normally act as one picture. Set a group's blend mode to **Pass Through** to let its layers blend with everything below the group.

## Masks and clipping
- **Layer ▸ Add mask** hides nothing at first; paint black on the mask to hide and white to show. **Mask from selection** starts from the selection instead. Click the mask's thumbnail to paint on it, and the layer's thumbnail to go back.
- **Invert mask** swaps hidden and shown, **Apply mask** bakes it into the layer, and **Delete mask** removes it. Properties sets the mask's density and feather.
- **Vector masks** come from paths: draw with the Pen, then use **Create vector mask** from its Path menu.
- A **clipping mask** (Layer ▸ Clipping mask) shows a layer only where the layer below it has paint.
- **Blend If** in Properties hides a layer's light or dark parts, or lets the layers below show through them.

## Adjustment and fill layers
Every adjustment in the **Adjust** menu can be a live **adjustment layer**: it changes everything below it, and you can change its settings or switch it off at any time. Choose **As adjustment layer** in the adjustment's panel.

**Layer ▸ New fill layer** adds a solid colour, gradient or pattern layer. Patterns can be built-in or made from an image of your own.

Select an adjustment or fill layer to edit it in **Properties**. Gradients, blurs, distortions and some effects show handles on the canvas: drag them to place the centre, the ends or the reach.

## Layer styles
Properties holds a layer's **styles**: drop shadow, inner shadow, outer and inner glow, bevel and emboss, satin, colour, gradient and pattern overlays, and stroke. Pick one of the built-in styles for a quick start, add effects one by one, and switch them on and off. **Bake** turns the styles into pixels. Save your own styles as presets, or import Photoshop `.asl` files.

## Selections and transform
- Drag with the rectangle or ellipse, draw freely with the lasso, or click corners with the polygon tool (`Enter` closes it). The magic wand selects similar colour; turn off **Contiguous** to select it everywhere, and turn on **All layers** to sample what you see.
- Hold `Shift` to add to the selection, `Alt` to subtract and both to intersect, or pick the mode in the options row.
- The options row and the **Select** menu expand, contract, smooth, invert and clear the selection. **Feather** softens its edge.
- **Saved** keeps selections with the drawing to load later.
- **Copy to new layer** (`Ctrl+J`) and **Cut to new layer** (`Ctrl+Shift+J`) lift the selection onto a layer of its own.
- Painting, filling and filters stay inside the selection.

## Filters and effects
The **Adjust** menu holds every adjustment and filter, by kind: colour, blur, sharpen and noise, distort, pixelate, stylize, render, fill and effect lines. Each opens a panel with a live preview; **Apply** changes the layer, **As adjustment layer** keeps it live, and **As smart filter** keeps it on the layer where you can change or remove it later.

The **Render** effects (light rays, lens flare, clouds, fog, smoke, nebula, starfield and lightning) draw onto a new layer. **Effect lines** draws focus or speed lines as an editable path layer.

## Text and balloons
Click with the Text tool to add text; turn on **Wrap** in the text panel to wrap it in a box. The text panel sets the font, size, colour, outline and background, and styles part of the text when you select it: bold, italic, underline, strikethrough, size, font and colour. Add a **balloon** (speech, rounded, shout or thought) with a tail you can aim. Text stays editable until you convert it to paint (**Layer ▸ Convert to paint layer**).

## Shapes, pens and paths
- The **Shape** tool draws lines, ellipses, rectangles and polygons with the current brush. `Shift` keeps them square or at 45°, `Alt` draws from the centre, and **Fill** fills them.
- The **Pen** draws paths: click for corners, drag for curves, and click the first point or press `Enter` to finish. Click the point you just placed to cut its outgoing handle, so the next segment starts straight; drag from it to aim a new outgoing handle on its own. Holding `Alt` while you drag out a new point moves only its outgoing handle. On a path layer, drag its points and handles to reshape it.
- In the options row, **Curvature** turns the Pen into a curve tool: click through points and a smooth curve runs through them. Click the first point to close it, or double-click or press `Enter` to end it open.
- The pen's **Path** menu makes a selection from the path, fills or strokes it on the layer below, makes a vector mask, transforms it, or turns it into paint.

Pick a vector layer and the tool rail swaps to the **vector toolbox**. The painting tools (Brush, Eraser, Smudge, Mixer, Fill, Gradient and Liquify) are hidden, because they only paint pixels; a paint layer brings them back. A tool that works on both kinds of layer stays picked. A painting tool gives way to **Select Shape**, or to the vector tool you used last. **Settings ▸ Interface ▸ Tool dock follows the layer** turns this off.

- **A button with a corner mark** holds a group: **Select** (Select Shape, Direct Select, Group Select, Lasso), **Draw** (Pen, Curvature, Pencil, Blob Brush, Smooth, Path Eraser, Join), **Shapes** (Rectangle, Ellipse, Polygon, Star, Line, Arc, Spiral, Rectangular grid, Connector), **Modify** (Free Transform, Rotate, Reflect, Scale, Distort, Blend, Puppet Warp, Repeat, Scissors and Knife, Width, Shape Builder), **Type** (Text, Type on a path) and **Navigate** (Pan, Zoom). Click it to use the tool it shows. Click it again, right-click it, or press and hold with a finger or pen to list the group by name. `Esc` closes the list.
- **`V` is Select Shape** on a vector layer and **`A` is Direct Select**, which shows a shape's points with one click. `Ctrl/⌘+T` moves the whole layer.
- **Rotate, Reflect and Scale** work on the selected shapes about a reference point. Click to set the point, then drag. **Free Transform** also shears: drag the middle of a side along that side.
- **Distort** puts a grid over the selected shapes. Drag its points to bend them. **Free distort** has four corners; **Perspective** has four corners and keeps straight lines straight; **Mesh** has up to 8 rows and columns of points. The bend stays editable: pick Distort again to change it, press **Reset** to take it off, or **Expand** to make it the shape's own points. **Appearance** lists it, and can hide or delete it.
- **Puppet Warp** bends shapes like rubber. Select shapes, then click on them to add pins. A pin you leave alone holds its part in place. Drag a pin, or press on the shape where there is none, and the shape bends with it. Remove a pin with `Alt`+click, or pick it and press `Delete`. **Stretch** lets pins pulled apart stretch the shape; without it the shape bends and keeps its size. The shape keeps its own points, so you can move the pins later. **Reset** puts every pin back, **Remove** takes the warp off, and **Expand** makes the bent outline the shape's own points. Shapes warped together share one set of pins. Two arms close together move together, so pin the one that should stay.
- **Repeat** lays out live copies of the selected shapes. Select shapes, pick Repeat, then **Radial** (round a circle below the shapes), **Grid** (rows and columns) or **Mirror** (one mirrored copy). Edit or recolour a shape and its copies follow. In the options row, change the layout, the number of instances, the radius, the gaps, or the mirror line's offset and angle. Clicking a copy selects the shapes it was made from. **Release** takes the copies away and **Expand** makes them plain shapes. The same commands are in the **Path** menu and the command palette.
- **Art, scatter and pattern brushes** draw artwork along a line instead of a plain stroke. Set the stroke to **Plain**, then pick one in the **Brush** list. **Art** (Taper, Comet) stretches one piece along the whole line. **Scatter** (Dots, Leaves, Confetti) places copies along it. **Pattern** (Chain, Zigzag, Stitch) repeats a tile a whole number of times, so a closed shape has no gap. The stroke width sets the size, and the **Width** tool shapes art and pattern brushes too. **⋯** beside the list has the options of the selected line: **Colours** (the artwork's own, or tints of the stroke colour), **Flip**, and for a scatter brush the spacing, scatter, size, turn and whether copies stay upright. To make your own brush, select shapes and choose **Path ▸ New Art Brush**, **New Scatter Brush** or **New Pattern Brush**. It is saved with the drawing, where **⋯** can rename or delete it; lines drawn with a deleted brush keep it. **Appearance ▸ Expand** and **Outline Stroke** turn the artwork into shapes.
- **Blend** makes in-between shapes from one shape to the next. Click one shape, then another; or select two or more and press `Ctrl/⌘+Alt+B`. Outline, colour, opacity and stroke width change step by step. It stays live: move an end with Group Select, or edit or recolour it, and the steps follow. In the options row, choose a number of **steps**, a **distance** between them, or **Smooth colour**. To make the steps follow a path, select the blend and the path and press **Spine**; **Align to path** also turns each step. **Straight** undoes the spine, **Reverse** swaps the stacking order, **Release** (`Ctrl/⌘+Alt+Shift+B`) takes the steps away, and **Expand** makes them plain shapes.
- **Smooth, Path Eraser and Join** are brushes for paths. Drag along an outline to smooth it, across it to remove that part, or from one open end to another to join them.
- **Arc, Spiral and Rectangular grid** are drawn as lines, with their own settings in the options row. They need a vector layer; on a paint layer the notice offers one.
- **Customise toolbar**: click the VECTOR heading, or use **Settings ▸ Interface ▸ Vector toolbar tools**, to choose which tools the rail shows. A hidden tool still works from the command palette.
- **A painting shortcut on a vector layer**, such as `B` or `E`, keeps your tool and offers **New paint layer above** or **Convert to paint**. So does touching the layer with a painting tool.
- **The task bar** appears under the shapes you select. With two or more: Unite, Minus Front, Group, Clipping mask and Compound path. With one: Edit points and Ungroup. Always: Join, Delete, **Properties** and **More**, the full shape menu. It hides while you drag, and while you edit points, cut, set widths or use Shape Builder.
- **The Properties panel** follows the selected shapes. Type an exact position, size or turn; lengths take units (`10mm`, `2in`) and arithmetic (`*2`, `50%`). Below are fill, stroke, corner radius, and the settings of a connector or symbol. **Opacity** and **Blend** belong to the shape itself: its fill, stroke and arrowheads fade together, and it blends with the shapes below it on the same layer. A field reads *mixed* when the shapes differ.

## Rulers, guides, symmetry and perspective
Open the **Guides** button in the header, or the **View ▸ Guides** menu.

- **Rulers** (`Shift+R`): drag from a ruler to make a guide line, and drag a guide back onto the ruler to remove it. **Edit guides** (`Shift+G`) moves and turns them; **Measure** (`Shift+D`) reads distances and angles.
- **Grid**: set its size and subdivisions, and snap to it.
- **Symmetry** (`Y`): mirror vertically, horizontally or both, or repeat around a centre with up to 24 spokes. `Shift+Y` moves the axis. On a vector layer each new shape, Pencil or Blob Brush stroke and Pen path gets its copies too, as shapes of their own, in one undo step; connectors do not.
- **Perspective**: one to five vanishing points; strokes can snap to them. `Shift+P` edits the points.

## Comic panels
Pick the **Panel** tool and choose a page layout in the options row, or drag to draw a frame. Drag across a frame to cut it in two, drag a corner to reshape it, and drag a frame line to move it. Each panel clips its own art. The tool's panel sets the gutter, margin and border width for every frame at once.

To draw in another panel, start the stroke in it: the stroke goes on the layer you last used there, or on the panel's top paint layer, and a message names it. A stroke that starts in a gutter stays on the picked layer, and so does every stroke while you have a layer outside the panels picked. **Settings ▸ Brush ▸ Draw in the panel under the pen** turns this off.

## Wet media and paper
- **Paper** (File ▸ Paper…) gives the whole drawing a surface: smooth, a watercolour or drawing paper, linen or canvas. Dry brushes catch its tooth and wet paint soaks into it. **Apply paper colour to Background** tints the background like the sheet.
- **Watercolour and oil brushes** keep moving after you lift the pen: the paint spreads, blooms and dries. The header then shows a **tilt pad**, which makes wet paint run downhill, and a **Dry** button that sets it at once.
- **Impasto** brushes build up thick paint that catches the light; blender brushes smooth it.
- The **Mixer** brush mixes like real paint. **Wet** sets how much canvas paint it drags, **Load** how much paint it carries, and **Mix** how much the canvas colour mixes in. **Keep colour** holds what it picked up between strokes, **Clean** empties it, and `Alt`-click (or **Load from canvas**) fills it with the paint under the brush.

## Animation
Turn on animation with **View ▸ Panels ▸ Animation** (`Shift+A`). The timeline adds frames (`N`), holds them, and plays them (`K`). Step with `,` and `.`. Onion skins (`O`) show the frames before and after. Tracks, markers, a play range, and batch timing for frames sit in the timeline too. Export the animation as MP4, an animated GIF or a set of PNG files.

## Recording and time-lapse
**View ▸ Capture ▸ Record drawing** records every step as you paint. **Replay recording** plays a recording back on the canvas, and **Export timelapse** turns it into a video. onepaint can also replay happypaint recordings.

## Files: open, save and export
- **New canvas** (`Ctrl+N`) sets the size, resolution and paper; **New or open drawing** shows the gallery of your recent drawings.
- **Open** (`Ctrl+O`) reads onepaint and happypaint drawings, books and recordings, Photoshop `.psd` and `.psb` files, and PNG, JPEG, WebP, TIFF and PPM images.
- **Save** (`Ctrl+S`) keeps the drawing with all its layers. A Photoshop file saves back as Photoshop, in its own colour mode and depth.
- **Export** (`Ctrl+Shift+E`) writes PNG, JPEG, TIFF, PPM or PSD, at any scale.
- **Insert image** places a picture as a new layer, and **Paste image** pastes one from the clipboard.
- onepaint saves your work as you go. If it closes unexpectedly, it offers to recover the drawing next time.

## Printing and colour checks
**View ▸ Print preview** shows how the drawing will print on a press, with paper white and black ink if you like. Load a press profile (`.icc`) to preview a particular press. **Non-printable colours** marks colours the press can't reach, and **Grayscale** (`Ctrl+Y`) checks your values.

## Settings
**Edit ▸ Settings** (`Ctrl+,`) sets:

- how many drawings can be open, and whether tabs show;
- the largest brush size, and whether brush size follows the canvas or the screen;
- how the brush cursor looks;
- how many steps you can undo;
- your keyboard shortcuts: click one and press the new keys;
- whether onepaint uses the system's title bar (takes effect when it starts again).

The light and dark themes switch from **View ▸ Workspace**.

## Updates
When a newer onepaint is out, a card offers **Install and restart** or **Later**. onepaint looks shortly after it starts and every six hours, and nothing is installed until you choose it. **Help ▸ Check for updates** looks at once.

You are asked about unsaved drawings before onepaint restarts. If you installed the `.deb` or `.rpm` package on Linux, your system asks for your password first.

## Shortcuts and gestures
**Help ▸ Shortcuts & gestures** (`?`) lists every shortcut, including any you have changed. On a touch screen:

- pinch to zoom and rotate, and drag two fingers to pan;
- tap two fingers to undo and three to redo;
- touch and hold to pick a colour;
- swipe three fingers down for copy and paste;
- tap four fingers to hide or show the workspace.

While you draw with a pen, onepaint ignores your palm on the screen.
