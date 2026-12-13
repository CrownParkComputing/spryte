#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
"""Build a Panasonic FZ-1 "REAL 3DO Interactive Multiplayer" in Blender.

Built as a real-time asset for an emulator front end: the console is orbited,
so every side is modelled, and the CD drawer is a separate node with a baked
`TrayOpen` animation the front end can play forwards to open and backwards to
close. The disc carries its own material so a front end can drop the current
game's label straight onto it.

Procedural and re-runnable: every part comes from this script, so a correction
is an edit here rather than a nudge in the viewport.

    blender --background --python build_fz1.py
    blender --background --python build_fz1.py -- --open-tray --engine cycles

Built from the FZ-1 service manual's own elevations (1-3, "Location of
Controls and Components"), scaled against the published 284 x 268 x 88 mm and
checked against Evan-Amos's photographs:
  * Four fluted corner columns carry the case; the faces between them are set
    back, and the machine stands on the columns rather than on separate feet.
  * Front-loading motorised CD tray - the FZ-1 is the tray loader; the later
    FZ-10 is the top loader.
  * Front, left to right: POWER on the left column, then READY, the 136 x 26 mm
    tray door dead centre, ACCESS, and OPEN/CLOSE on the right column. The
    CONTROLLER port (D-sub 9) sits low, 35 mm right of centre.
  * Rear, left to right as you stand behind it: EXPANSION, CH SELECT, RF OUT,
    S-VIDEO OUT, VIDEO OUT, AUDIO OUT R and L, then the power cord. There is
    no CH SELECT on the front - that was the mistake this model started with.
  * READY is a red lamp, CD ACCESS a green one. AV EXPANSION is a cover low on
    the right flank.

Everything is in metres at real scale, so the model drops into a scene at 1:1.
"""
import argparse
import math
import sys
from pathlib import Path

import bpy
from mathutils import Vector

MM = 0.001
W, D, H = 284 * MM, 268 * MM, 88 * MM          # the published case size
OUT = Path(__file__).resolve().parent


# --- small helpers ---------------------------------------------------------

def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def box(name, size, location, bevel=1.2 * MM, segments=2, parent=None):
    """An axis-aligned box with a bevelled edge, which is most of this case."""
    bpy.ops.mesh.primitive_cube_add(size=1, location=location)
    obj = bpy.context.active_object
    obj.name = name
    obj.scale = Vector(size)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    if bevel:
        modifier = obj.modifiers.new('Bevel', 'BEVEL')
        modifier.width = bevel
        modifier.segments = segments
        modifier.limit_method = 'ANGLE'
        modifier.angle_limit = math.radians(40)
    if parent:
        obj.parent = parent
    return obj


def cylinder(name, radius, depth, location, rotation=(0, 0, 0), vertices=24, parent=None):
    bpy.ops.mesh.primitive_cylinder_add(radius=radius, depth=depth, vertices=vertices,
                                        location=location, rotation=rotation)
    obj = bpy.context.active_object
    obj.name = name
    if parent:
        obj.parent = parent
    return obj


def empty(name, location=(0, 0, 0), parent=None):
    obj = bpy.data.objects.new(name, None)
    obj.location = location
    bpy.context.collection.objects.link(obj)
    if parent:
        obj.parent = parent
    return obj


def material(name, colour, roughness=0.5, metallic=0.0, emission=None, strength=1.0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes['Principled BSDF']
    bsdf.inputs['Base Color'].default_value = (*colour, 1.0)
    bsdf.inputs['Roughness'].default_value = roughness
    bsdf.inputs['Metallic'].default_value = metallic
    if emission is not None:
        bsdf.inputs['Emission Color'].default_value = (*emission, 1.0)
        bsdf.inputs['Emission Strength'].default_value = strength
    return mat


def paint(obj, mat):
    obj.data.materials.clear()
    obj.data.materials.append(mat)
    return obj


def text(name, body, size, location, rotation=(math.pi / 2, 0, 0), extrude=0.3 * MM,
         align='CENTER', parent=None):
    """Badge lettering, extruded just enough to catch the light."""
    bpy.ops.object.text_add(location=location, rotation=rotation)
    obj = bpy.context.active_object
    obj.name = name
    obj.data.body = body
    obj.data.size = size
    obj.data.extrude = extrude
    obj.data.align_x = align
    obj.data.align_y = 'CENTER'
    if parent:
        obj.parent = parent
    return obj


def action_curves(action, slot=None):
    """Blender 4.4+ keeps curves in a slot's channelbag, older ones in fcurves."""
    try:
        return list(action.fcurves)
    except AttributeError:
        pass
    curves = []
    for layer in action.layers:
        for strip in layer.strips:
            bag = strip.channelbag(slot) if slot else None
            if bag is None and strip.channelbags:
                bag = strip.channelbags[0]
            if bag:
                curves.extend(bag.fcurves)
    return curves


def animate_tray(tray_root, travel, frames=36):
    """A `TrayOpen` action: closed on frame 1, fully out on the last frame.

    The front end plays it forwards to open and backwards to close, so the
    whole drawer behaviour travels inside the glTF rather than being
    reimplemented in every front end.
    """
    scene = bpy.context.scene
    scene.render.fps = 60
    scene.frame_start, scene.frame_end = 1, frames
    tray_root.animation_data_create()
    action = bpy.data.actions.new('TrayOpen')
    tray_root.animation_data.action = action
    if hasattr(action, 'slots'):                      # Blender 4.4+ slotted actions
        slot = action.slots.new(id_type='OBJECT', name='TrayOpen')
        tray_root.animation_data.action_slot = slot
    rest = tray_root.location.y
    tray_root.location.y = 0.0
    tray_root.keyframe_insert('location', index=1, frame=1)
    tray_root.location.y = travel
    tray_root.keyframe_insert('location', index=1, frame=frames)
    for curve in action_curves(action, slot if hasattr(action, 'slots') else None):
        for point in curve.keyframe_points:
            point.interpolation = 'BEZIER'
            point.easing = 'EASE_IN_OUT'
    tray_root.location.y = rest
    return action


# --- outline geometry ------------------------------------------------------

def rounded_rect(x0, y0, x1, y1, radii, segments=8):
    """A rounded rectangle, counter-clockwise, with a radius per corner."""
    if not hasattr(radii, '__len__'):
        radii = (radii,) * 4
    arcs = ((x0, y0, radii[0], 180.0), (x1, y0, radii[1], 270.0),
            (x1, y1, radii[2], 0.0), (x0, y1, radii[3], 90.0))
    signs = ((1, 1), (-1, 1), (-1, -1), (1, -1))
    points = []
    for (cx, cy, r, start), (sx, sy) in zip(arcs, signs):
        if r <= 0:
            points.append((cx, cy))
            continue
        centre = (cx + sx * r, cy + sy * r)
        for step in range(segments + 1):
            angle = math.radians(start + 90.0 * step / segments)
            points.append((centre[0] + r * math.cos(angle),
                           centre[1] + r * math.sin(angle)))
    trimmed = []
    for point in points:
        if not trimmed or math.dist(point, trimmed[-1]) > 1e-6:
            trimmed.append(point)
    if math.dist(trimmed[0], trimmed[-1]) < 1e-6:
        trimmed.pop()
    return trimmed


def prism(name, outline, z0, z1, bevel=1.0 * MM, segments=2, parent=None):
    """Extrude a closed outline between two heights - the case shells."""
    count = len(outline)
    verts = [(x, y, z0) for x, y in outline] + [(x, y, z1) for x, y in outline]
    faces = [list(range(count - 1, -1, -1)), list(range(count, 2 * count))]
    for index in range(count):
        nxt = (index + 1) % count
        faces.append([index, nxt, nxt + count, index + count])
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    if bevel:
        modifier = obj.modifiers.new('Bevel', 'BEVEL')
        modifier.width = bevel
        modifier.segments = segments
        modifier.limit_method = 'ANGLE'
        modifier.angle_limit = math.radians(40)
    if parent:
        obj.parent = parent
    return obj


def disc_mesh(name, outer, inner, thickness, location, segments=96, parent=None):
    """A CD as a UV-mapped annulus, so a label image lands square on its face.

    UVs put the disc's bounding square on the whole 0-1 range: a square piece
    of cover art fills the disc exactly, which is what a front end wants.
    """
    verts = []
    for radius, z in ((outer, thickness / 2), (inner, thickness / 2),
                      (outer, -thickness / 2), (inner, -thickness / 2)):
        for step in range(segments):
            angle = 2 * math.pi * step / segments
            verts.append((radius * math.cos(angle), radius * math.sin(angle), z))

    def ring(index, step):
        return index * segments + step % segments

    faces = []
    for i in range(segments):
        j = i + 1
        faces.append([ring(0, i), ring(0, j), ring(1, j), ring(1, i)])   # label side
        faces.append([ring(2, i), ring(3, i), ring(3, j), ring(2, j)])   # read side
        faces.append([ring(0, i), ring(2, i), ring(2, j), ring(0, j)])   # outer rim
        faces.append([ring(1, i), ring(1, j), ring(3, j), ring(3, i)])   # hub rim
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    layer = mesh.uv_layers.new(name='UVMap')
    for polygon in mesh.polygons:
        for loop in polygon.loop_indices:
            x, y, _ = verts[mesh.loops[loop].vertex_index]
            layer.data[loop].uv = (0.5 + x / (2 * outer), 0.5 + y / (2 * outer))
    obj = bpy.data.objects.new(name, mesh)
    obj.location = location
    bpy.context.collection.objects.link(obj)
    if parent:
        obj.parent = parent
    return obj


def label_image(path=None, size=512):
    """The disc's label texture: a supplied PNG/JPG, or a blank disc."""
    if path:
        image = bpy.data.images.load(str(Path(path).expanduser().resolve()))
        image.name = 'DiscLabel'
        image.pack()
        return image
    image = bpy.data.images.new('DiscLabel', size, size, alpha=True)
    pixels = [0.0] * (size * size * 4)
    for row in range(size):
        dy = (row + 0.5) / size - 0.5
        for column in range(size):
            dx = (column + 0.5) / size - 0.5
            r = math.hypot(dx, dy) * 2.0
            offset = (row * size + column) * 4
            if r > 1.0:
                continue
            if r < 0.40:                                  # the printed label
                value = 0.055 + 0.015 * math.cos(r * 24.0)
                pixels[offset:offset + 4] = [value, value * 1.03, value * 1.12, 1.0]
            elif r < 0.43:                                # the stacking ring
                pixels[offset:offset + 4] = [0.30, 0.31, 0.33, 1.0]
            else:                                         # the data area
                band = 0.5 + 0.5 * math.sin(r * 180.0)
                value = 0.42 + 0.10 * band
                pixels[offset:offset + 4] = [value * 0.98, value, value * 1.06, 1.0]
    image.pixels.foreach_set(pixels)
    image.pack()
    return image


def textured(name, image, roughness=0.26, metallic=0.25):
    """A material whose base colour is an image - the swappable disc label."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes['Principled BSDF']
    bsdf.inputs['Roughness'].default_value = roughness
    bsdf.inputs['Metallic'].default_value = metallic
    node = mat.node_tree.nodes.new('ShaderNodeTexImage')
    node.image = image
    node.location = (-420, 220)
    mat.node_tree.links.new(node.outputs['Color'], bsdf.inputs['Base Color'])
    return mat


def box_mesh(name, boxes, parent=None):
    """Many axis-aligned boxes in one mesh - one object, one boolean."""
    verts, faces = [], []
    for (cx, cy, cz), (sx, sy, sz) in boxes:
        base = len(verts)
        for i in (0, 1):
            for j in (0, 1):
                for k in (0, 1):
                    verts.append((cx + (i * 2 - 1) * sx / 2,
                                  cy + (j * 2 - 1) * sy / 2,
                                  cz + (k * 2 - 1) * sz / 2))
        v = lambda i, j, k: base + 4 * i + 2 * j + k
        faces += [[v(0, 0, 0), v(0, 0, 1), v(0, 1, 1), v(0, 1, 0)],
                  [v(1, 0, 0), v(1, 1, 0), v(1, 1, 1), v(1, 0, 1)],
                  [v(0, 0, 0), v(1, 0, 0), v(1, 0, 1), v(0, 0, 1)],
                  [v(0, 1, 0), v(0, 1, 1), v(1, 1, 1), v(1, 1, 0)],
                  [v(0, 0, 0), v(0, 1, 0), v(1, 1, 0), v(1, 0, 0)],
                  [v(0, 0, 1), v(1, 0, 1), v(1, 1, 1), v(0, 1, 1)]]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    if parent:
        obj.parent = parent
    return obj


def carve(body, cutter, root):
    """Subtract a cutter and mark it so finalise() drops it rather than ships it."""
    modifier = body.modifiers.new(cutter.name, 'BOOLEAN')
    modifier.operation = 'DIFFERENCE'
    modifier.object = cutter
    modifier.solver = 'EXACT'
    cutter.hide_render = cutter.hide_viewport = True
    cutter.parent = root
    return cutter


# --- the console -----------------------------------------------------------
#
# Every number below is measured off the FZ-1 service manual's own elevations
# (section 1-3, "Location of Controls and Components"), scaled against the
# published 284 x 268 x 88 mm, and cross-checked against Evan-Amos's
# photographs of the machine. Distances are mm, heights are above the table.

COL = 53 * MM                 # the fluted corner columns, in plan
COL_R = 20 * MM               # the radius their outer corner turns through
RIB_R = 2.4 * MM              # one flute
RIB_PITCH = 5.9 * MM          # ~17 flutes around each column
RIB_PROUD = 0.95 * MM
PLINTH = 9 * MM               # the body rides on the columns, clear of the table
BODY_TOP = 84.5 * MM          # the columns' flat top; the lid takes it to H
SET_FB = 9 * MM               # front and rear faces, set back from the columns
SET_LR = 6 * MM               # the flanks, set back from the columns
FRONT = -D / 2 + SET_FB       # the fascia plane
REAR = D / 2 - SET_FB
FLANK = W / 2 - SET_LR
LEDGE = 28 * MM               # where the fascia steps out below the controls
WELL = REAR - 11 * MM         # floor of the rear connector bay


def column_profile(sx, sy, inset):
    """Points and outward normals along a corner column's two exposed faces."""
    path = [((sx * (W / 2 - COL), sy * (D / 2 - inset)), (0.0, float(sy))),
            ((sx * (W / 2 - COL_R), sy * (D / 2 - inset)), (0.0, float(sy)))]
    centre = (sx * (W / 2 - COL_R), sy * (D / 2 - COL_R))
    for step in range(1, 12):
        angle = math.pi / 2 * step / 12
        normal = (sx * math.sin(angle), sy * math.cos(angle))
        path.append(((centre[0] + normal[0] * (COL_R - inset),
                      centre[1] + normal[1] * (COL_R - inset)), normal))
    path += [((sx * (W / 2 - inset), sy * (D / 2 - COL_R)), (float(sx), 0.0)),
             ((sx * (W / 2 - inset), sy * (D / 2 - COL)), (float(sx), 0.0))]
    return path


def along(path, pitch):
    """Walk a polyline at a fixed pitch, interpolating position and normal."""
    marks = [0.0]
    for (a, _), (b, _) in zip(path, path[1:]):
        marks.append(marks[-1] + math.dist(a, b))
    count = max(1, round(marks[-1] / pitch))
    out = []
    for index in range(count + 1):
        target = marks[-1] * index / count
        for seg in range(len(marks) - 1):
            if marks[seg] <= target <= marks[seg + 1]:
                span = marks[seg + 1] - marks[seg]
                t = 0.0 if span < 1e-9 else (target - marks[seg]) / span
                (ax, ay), (anx, any_) = path[seg]
                (bx, by), (bnx, bny) = path[seg + 1]
                nx, ny = anx + (bnx - anx) * t, any_ + (bny - any_) * t
                scale = math.hypot(nx, ny) or 1.0
                out.append(((ax + (bx - ax) * t, ay + (by - ay) * t),
                            (nx / scale, ny / scale)))
                break
    return out


def build(open_tray=False, disc_label=None):
    palette = {
        'case': material('Case', (0.019, 0.019, 0.021), roughness=0.72),
        'lid': material('Lid', (0.029, 0.029, 0.031), roughness=0.86),
        'panel': material('Panel', (0.018, 0.018, 0.020), roughness=0.34),
        'tray': material('Tray', (0.021, 0.021, 0.023), roughness=0.30),
        'bronze': material('Bronze', (0.330, 0.268, 0.168), roughness=0.34,
                           metallic=0.80),
        'gold': material('Gold', (0.700, 0.540, 0.210), roughness=0.28,
                         metallic=0.85),
        'badge': material('Badge', (0.400, 0.410, 0.430), roughness=0.36,
                          metallic=0.55),
        'ready': material('ReadyLed', (0.30, 0.02, 0.02), roughness=0.22,
                          emission=(1.00, 0.10, 0.05), strength=3.0),
        'access': material('AccessLed', (0.03, 0.26, 0.08), roughness=0.22,
                           emission=(0.15, 1.00, 0.28), strength=3.0),
        'port': material('Port', (0.009, 0.009, 0.010), roughness=0.80),
        'metal': material('Metal', (0.40, 0.41, 0.43), roughness=0.32,
                          metallic=0.90),
        'foot': material('Foot', (0.014, 0.014, 0.014), roughness=0.92),
        'disc': textured('Disc', label_image(disc_label)),
    }

    root = bpy.data.objects.new('FZ1', None)
    bpy.context.collection.objects.link(root)

    # The slab between the columns: its faces are the fascia, the rear and the
    # flanks, each set back from the corners by the step the elevations show.
    body = paint(box('Body', (W - 2 * SET_LR, D - 2 * SET_FB, BODY_TOP - PLINTH),
                     (0, 0, (PLINTH + BODY_TOP) / 2), bevel=2.0 * MM), palette['case'])
    body.parent = root

    # The four fluted corner columns - the shape everyone recognises. They run
    # the full height and carry the case: the machine stands on them.
    for sx in (-1, 1):
        for sy in (-1, 1):
            tag = f'{"F" if sy < 0 else "B"}{"L" if sx < 0 else "R"}'
            x0, x1 = sorted((sx * (W / 2 - RIB_PROUD), sx * (W / 2 - COL)))
            y0, y1 = sorted((sy * (D / 2 - RIB_PROUD), sy * (D / 2 - COL)))
            radii = [0.0] * 4
            corner = {(-1, -1): 0, (1, -1): 1, (1, 1): 2, (-1, 1): 3}[(sx, sy)]
            radii[corner] = COL_R - RIB_PROUD
            shell = paint(prism(f'Column{tag}', rounded_rect(x0, y0, x1, y1, radii, 10),
                                0.0, BODY_TOP, bevel=2.0 * MM), palette['case'])
            shell.parent = root
            for index, (point, _) in enumerate(along(column_profile(sx, sy, RIB_R), RIB_PITCH)):
                rib = paint(cylinder(f'Rib{tag}{index}', RIB_R, BODY_TOP - PLINTH - 1 * MM,
                                     (point[0], point[1], (BODY_TOP + PLINTH) / 2),
                                     vertices=12), palette['case'])
                rib.parent = root
            pad = paint(cylinder(f'Foot{tag}', 16 * MM, 2.4 * MM,
                                 (sx * (W / 2 - 26 * MM), sy * (D / 2 - 26 * MM), 1.0 * MM),
                                 vertices=20), palette['foot'])
            pad.parent = root

    # The top: a textured lid, proud of the case and inset from its edges, with
    # the wordmark moulded into it rather than printed on it.
    lid = paint(prism('Lid', rounded_rect(-120 * MM, -111 * MM, 120 * MM, 111 * MM,
                                          30 * MM, 10), BODY_TOP, H, bevel=1.0 * MM),
                palette['lid'])
    lid.parent = root
    for name, body_text, size, where in (
            ('LidPanasonic', 'Panasonic', 26 * MM, (-10 * MM, 12 * MM)),
            ('LidReal', 'R·E·A·L', 10 * MM, (34 * MM, -19 * MM)),
            ('LidMultiplayer', '3DO INTERACTIVE MULTIPLAYER', 3.4 * MM,
             (34 * MM, -29 * MM))):
        mark = paint(text(name, body_text, size, (where[0], where[1], H - 0.1 * MM),
                          rotation=(0, 0, 0), extrude=0.45 * MM), palette['panel'])
        mark.parent = root

    # Authority: Brief 034, The screen; service manual 1-2/1-3; ref photographs.
    # The real lid has no display. This virtual 4:3 inset is a host choice,
    # centred within the measured 240 x 222 mm lid, 22 mm from its side edges.
    # Its 196 x 147 mm aperture clears the lid's 30 mm corner radii. A physical
    # screen drawing would be needed to claim hardware screen dimensions.
    glass = material('ScreenGlass', (0.008, 0.010, 0.012), roughness=0.12)
    bsdf = glass.node_tree.nodes['Principled BSDF']
    bsdf.inputs['IOR'].default_value = 1.5
    bsdf.inputs['Transmission Weight'].default_value = 0.15
    screen_mesh = bpy.data.meshes.new('ScreenSurface')
    screen_mesh.from_pydata([(-98 * MM, -73.5 * MM, H + 1 * MM),
                             (98 * MM, -73.5 * MM, H + 1 * MM),
                             (98 * MM, 73.5 * MM, H + 1 * MM),
                             (-98 * MM, 73.5 * MM, H + 1 * MM)], [], [(0, 1, 2, 3)])
    screen = bpy.data.objects.new('Screen', screen_mesh)
    bpy.context.collection.objects.link(screen)
    screen.parent = root
    paint(screen, glass)
    uv = screen_mesh.uv_layers.new(name='ScreenUV')
    # Viewed from the front: image top points toward the rear; glTF flips V.
    for loop, coord in zip(uv.data, ((0, 0), (1, 0), (1, 1), (0, 1))):
        loop.uv = coord

    # --- the fascia --------------------------------------------------------
    # Below the controls the face steps forward again; the controller port is
    # cut into that lower band, 35 mm right of centre.
    ledge = paint(box('FasciaLedge', (2 * (W / 2 - COL), 4 * MM, LEDGE - PLINTH),
                      (0, FRONT - 2 * MM, (PLINTH + LEDGE) / 2), bevel=0.6 * MM),
                  palette['case'])
    ledge.parent = root

    tray_w, tray_h = 136 * MM, 25.8 * MM
    tray_z = 68.6 * MM
    port_x, port_z = 35 * MM, 21.4 * MM

    carve(body, box_mesh('FasciaCut', [
        ((0, FRONT + 4 * MM, tray_z), (tray_w + 2.4 * MM, 14 * MM, tray_h + 2.4 * MM)),
    ]), root)
    carve(ledge, box_mesh('PortCut', [
        ((port_x, FRONT - 1 * MM, port_z), (27 * MM, 14 * MM, 11 * MM)),
    ]), root)

    # --- the drawer --------------------------------------------------------
    # Its own node, so a front end animates one thing. The door, the platter
    # and the disc all ride on TrayRoot; nothing else moves.
    tray_root = empty('TrayRoot', (0, 0, 0), parent=root)
    door = paint(box('TrayDoor', (tray_w, 10 * MM, tray_h),
                     (0, FRONT + 4.8 * MM, tray_z), bevel=0.6 * MM), palette['tray'])
    door.parent = tray_root
    badge = paint(text('DoorPanasonic', 'Panasonic', 9.6 * MM,
                       (0, FRONT - 0.3 * MM, tray_z), extrude=0.5 * MM), palette['gold'])
    badge.parent = tray_root

    platter = paint(box('TrayPlatter', (128 * MM, 150 * MM, 3 * MM),
                        (0, FRONT + 84 * MM, 64.5 * MM), bevel=0.6 * MM), palette['tray'])
    platter.parent = tray_root
    well = paint(cylinder('TrayWell', 61 * MM, 2 * MM, (0, FRONT + 70 * MM, 65.5 * MM),
                          vertices=48), palette['port'])
    well.parent = tray_root
    hub = paint(cylinder('TrayHub', 9 * MM, 3 * MM, (0, FRONT + 70 * MM, 66.3 * MM),
                         vertices=32), palette['panel'])
    hub.parent = tray_root

    # The disc keeps its own material: a front end swaps this texture for the
    # label of whatever is being played.
    disc = paint(disc_mesh('Disc', 60 * MM, 7.5 * MM, 1.2 * MM,
                           (0, FRONT + 70 * MM, 67.1 * MM)), palette['disc'])
    disc.parent = tray_root

    animate_tray(tray_root, travel=-130 * MM)
    bpy.context.scene.frame_set(bpy.context.scene.frame_end if open_tray else 1)

    # --- POWER and OPEN/CLOSE ---------------------------------------------
    # Both are bronze bars let into the corner columns, at the same height:
    # POWER at the far left, OPEN/CLOSE at the far right.
    for name, sx, label in (('Power', -1, 'POWER'), ('OpenClose', 1, 'OPEN/CLOSE')):
        x = sx * 110 * MM
        bed = paint(box(f'{name}Bed', (33 * MM, 4 * MM, 11 * MM),
                        (x, -D / 2 + 1 * MM, 55.3 * MM), bevel=0.5 * MM), palette['panel'])
        bed.parent = root
        key = paint(box(f'{name}Button', (29 * MM, 6 * MM, 7.8 * MM),
                        (x, -D / 2 - 1.5 * MM, 55.3 * MM), bevel=2.6 * MM, segments=3),
                    palette['bronze'])
        key.parent = root
        cap = paint(text(f'{name}Label', label, 2.6 * MM,
                         (x + 3 * MM, -D / 2 - 4.6 * MM, 54.6 * MM), extrude=0.25 * MM),
                    palette['panel'])
        cap.parent = root

    # --- indicators, markings and the controller port ----------------------
    fascia = FRONT - 0.3 * MM
    indicator = paint(box('ReadyWindow', (11 * MM, 1.2 * MM, 15 * MM),
                          (-77 * MM, FRONT - 0.3 * MM, 42 * MM), bevel=0.4 * MM),
                      palette['panel'])
    indicator.parent = root
    ready = paint(cylinder('ReadyLamp', 1.8 * MM, 2 * MM, (-77 * MM, FRONT - 1.6 * MM, 45 * MM),
                           rotation=(math.pi / 2, 0, 0), vertices=16), palette['ready'])
    ready.parent = root
    access = paint(cylinder('AccessLamp', 1.8 * MM, 2 * MM, (78 * MM, FRONT - 1.1 * MM, 45 * MM),
                            rotation=(math.pi / 2, 0, 0), vertices=16), palette['access'])
    access.parent = root

    marks = [
        ('Ready', 'READY', 3.2 * MM, -77 * MM, 51 * MM, 0.3),
        ('ThreeDo', '3DO', 2.4 * MM, -77 * MM, 36.5 * MM, 1.2),
        ('Access', 'ACCESS', 3.2 * MM, 78 * MM, 51 * MM, 0.3),
        ('CompactDisc', 'disc', 4.0 * MM, 78 * MM, 38 * MM, 0.3),
        ('DigitalAudio', 'DIGITAL AUDIO', 1.3 * MM, 78 * MM, 33.5 * MM, 0.3),
        ('Real', 'R·E·A·L', 5.2 * MM, 40 * MM, 50.5 * MM, 0.3),
        ('Interactive', '3DO INTERACTIVE MULTIPLAYER', 2.9 * MM, 40 * MM, 44.5 * MM, 0.3),
        ('Model', 'FZ-1', 3.2 * MM, 18 * MM, 37.5 * MM, 0.3),
        ('ControllerLabel', 'CONTROLLER', 2.4 * MM, 66 * MM, 18 * MM, 2.3),
    ]
    for name, body_text, size, x, z, stand in marks:
        mark = paint(text(name, body_text, size, (x, FRONT - stand * MM, z),
                          extrude=0.2 * MM), palette['badge'])
        mark.parent = root

    shell = paint(box('ControllerShell', (23 * MM, 3 * MM, 8.6 * MM),
                      (port_x, FRONT - 2.6 * MM, port_z), bevel=0.5 * MM), palette['metal'])
    shell.parent = root
    slot = paint(box('ControllerSlot', (18 * MM, 2 * MM, 4.4 * MM),
                     (port_x, FRONT - 3.2 * MM, port_z), bevel=0.3 * MM), palette['port'])
    slot.parent = root
    for pin in range(9):
        row, column = (0, pin) if pin < 5 else (1, pin - 5)
        tip = paint(cylinder(f'ControllerPin{pin}', 0.5 * MM, 3 * MM,
                             (port_x + (column - (2 if row == 0 else 1.5)) * 3.0 * MM,
                              FRONT - 3.0 * MM, port_z + (0.9 if row == 0 else -0.9) * MM),
                             rotation=(math.pi / 2, 0, 0), vertices=8), palette['metal'])
        tip.parent = root

    # --- the rear ----------------------------------------------------------
    # Order, left to right as you stand behind it: EXPANSION, CH SELECT,
    # RF OUT, S-VIDEO OUT, VIDEO OUT, AUDIO OUT R and L, then the power cord.
    carve(body, box_mesh('RearCut', [
        ((0, REAR - 4 * MM, 24.5 * MM), (178 * MM, 14 * MM, 31.5 * MM)),
    ]), root)

    expansion = paint(box('ExpansionSlot', (42 * MM, 5 * MM, 9.2 * MM),
                          (69.9 * MM, WELL + 2.5 * MM, 24.2 * MM), bevel=0.4 * MM),
                      palette['port'])
    expansion.parent = root
    edge = paint(box('ExpansionEdge', (38 * MM, 1.4 * MM, 2.2 * MM),
                     (69.9 * MM, WELL + 4.3 * MM, 24.2 * MM), bevel=0.2 * MM),
                 palette['metal'])
    edge.parent = root
    ch_body = paint(box('ChSelectBody', (11 * MM, 4 * MM, 8 * MM),
                        (39.4 * MM, WELL + 2 * MM, 27 * MM), bevel=0.4 * MM),
                    palette['port'])
    ch_body.parent = root
    ch_key = paint(box('ChSelectSlider', (4 * MM, 3 * MM, 4 * MM),
                       (37.6 * MM, WELL + 4.2 * MM, 27 * MM), bevel=0.4 * MM),
                   palette['panel'])
    ch_key.parent = root

    jacks = [('RfOut', 22.5 * MM, 4.8 * MM, 'metal'),
             ('VideoOut', -23.1 * MM, 4.4 * MM, 'port'),
             ('AudioR', -37.9 * MM, 4.4 * MM, 'port'),
             ('AudioL', -53.5 * MM, 4.4 * MM, 'port')]
    for name, x, radius, key in jacks:
        barrel = paint(cylinder(name, radius, 8 * MM, (x, WELL + 4 * MM, 26.7 * MM),
                                rotation=(math.pi / 2, 0, 0), vertices=20), palette[key])
        barrel.parent = root
        core = paint(cylinder(name + 'Pin', radius * 0.28, 9.5 * MM,
                              (x, WELL + 4 * MM, 26.7 * MM),
                              rotation=(math.pi / 2, 0, 0), vertices=10), palette['metal'])
        core.parent = root
    svideo = paint(cylinder('SVideoOut', 5.0 * MM, 7 * MM, (-2.2 * MM, WELL + 3.5 * MM, 26.7 * MM),
                            rotation=(math.pi / 2, 0, 0), vertices=24), palette['metal'])
    svideo.parent = root
    svideo_face = paint(cylinder('SVideoFace', 3.6 * MM, 4 * MM,
                                 (-2.2 * MM, WELL + 4.5 * MM, 26.7 * MM),
                                 rotation=(math.pi / 2, 0, 0), vertices=20), palette['port'])
    svideo_face.parent = root
    grommet = paint(cylinder('PowerCordGrommet', 4.5 * MM, 10 * MM,
                             (-70 * MM, WELL + 5 * MM, 36 * MM),
                             rotation=(math.pi / 2, 0, 0), vertices=16), palette['foot'])
    grommet.parent = root

    rear_marks = [('RearExpansion', 'EXPANSION', 2.2 * MM, 69.9 * MM, 17 * MM),
                  ('RearChSelect', 'CH SELECT', 2.2 * MM, 39.4 * MM, 17 * MM),
                  ('RearRf', 'RF OUT', 2.2 * MM, 22.5 * MM, 17 * MM),
                  ('RearSVideo', 'S-VIDEO OUT', 2.2 * MM, -2.2 * MM, 17 * MM),
                  ('RearVideo', 'VIDEO OUT', 2.2 * MM, -23.1 * MM, 17 * MM),
                  ('RearAudio', 'AUDIO OUT  R      L', 2.2 * MM, -45.7 * MM, 17 * MM)]
    for name, body_text, size, x, z in rear_marks:
        mark = paint(text(name, body_text, size, (x, WELL + 0.4 * MM, z),
                          rotation=(math.pi / 2, 0, math.pi), extrude=0.2 * MM),
                     palette['badge'])
        mark.parent = root
    for name, body_text, size, z in (('RearModel', 'MODEL No. FZ-1', 3.4 * MM, 70 * MM),
                                     ('RearMaker', 'PANASONIC   MADE IN JAPAN', 2.6 * MM,
                                      64 * MM)):
        mark = paint(text(name, body_text, size, (32 * MM, REAR + 0.3 * MM, z),
                          rotation=(math.pi / 2, 0, math.pi), extrude=0.25 * MM),
                     palette['panel'])
        mark.parent = root

    # --- vents, seams and the AV expansion bay -----------------------------
    vents = []
    for index in range(6):
        group, place = divmod(index, 3)
        vents.append(((-(42 + group * 23 + place * 7) * MM, REAR - 1 * MM, 69 * MM),
                      (4 * MM, 8 * MM, 16 * MM)))
    for sx in (-1, 1):
        for row, z in enumerate((64 * MM, 76 * MM)):
            for index in range(14):
                vents.append(((sx * (FLANK - 1 * MM), (-92 + index * 7) * MM, z),
                              (8 * MM, 2.6 * MM, 10 * MM)))
    for index in range(9):
        vents.append(((0, (-56 + index * 14) * MM, PLINTH - 1 * MM),
                      (120 * MM, 4 * MM, 6 * MM)))
    vents.append(((FLANK - 1 * MM, 2 * MM, 20.9 * MM), (6 * MM, 113 * MM, 26.4 * MM)))
    carve(body, box_mesh('VentCut', vents), root)
    carve(body, box_mesh('SeamCut', [
        ((sx * (FLANK - 0.5 * MM), 0, 54.7 * MM),
         (5 * MM, D - 2 * SET_FB - 20 * MM, 1.2 * MM)) for sx in (-1, 1)]), root)

    cover = paint(box('AvExpansionCover', (2 * MM, 111 * MM, 24.4 * MM),
                      (FLANK - 1.6 * MM, 2 * MM, 20.9 * MM), bevel=0.5 * MM),
                  palette['case'])
    cover.parent = root
    tab = paint(box('AvExpansionTab', (2.4 * MM, 18 * MM, 7 * MM),
                    (FLANK - 0.6 * MM, 2 * MM, 33 * MM), bevel=0.5 * MM), palette['case'])
    tab.parent = root
    av_label = paint(text('AvExpansionLabel', 'AV EXPANSION', 2.6 * MM,
                          (FLANK + 0.1 * MM, 2 * MM, 38.5 * MM),
                          rotation=(math.pi / 2, 0, math.pi / 2), extrude=0.2 * MM),
                     palette['badge'])
    av_label.parent = root

    # The underside, because the front end orbits under it: a recessed plate
    # with the rating label on it.
    plate = paint(box('BasePlate', (W - 70 * MM, D - 70 * MM, 1.6 * MM),
                      (0, 0, PLINTH - 0.4 * MM), bevel=0.5 * MM), palette['panel'])
    plate.parent = root
    label = paint(box('RatingLabel', (84 * MM, 46 * MM, 0.5 * MM),
                      (-38 * MM, -24 * MM, PLINTH - 1.3 * MM), bevel=0.2 * MM),
                  palette['badge'])
    label.parent = root
    return root


# The pieces a front end drives: left out of the static join so they stay
# addressable - press them, light them, tint them.
CONTROLS = ('PowerButton', 'OpenCloseButton', 'ReadyLamp', 'AccessLamp', 'Screen')


def finalise(root):
    """Turn the build into what a front end wants: real geometry, no helpers.

    Text becomes mesh, modifiers are applied, the boolean cutters are deleted
    rather than shipped, and everything that does not move is joined into one
    mesh so the console is a couple of draw calls instead of ninety.
    """
    bpy.ops.object.select_all(action='DESELECT')
    for obj in list(bpy.data.objects):
        if obj.type == 'FONT':
            bpy.context.view_layer.objects.active = obj
            obj.select_set(True)
            bpy.ops.object.convert(target='MESH')
            obj.select_set(False)

    cutters = [obj for obj in bpy.data.objects if obj.type == 'MESH' and obj.hide_render]
    for obj in bpy.data.objects:
        if obj.type != 'MESH' or obj in cutters:
            continue
        bpy.context.view_layer.objects.active = obj
        for modifier in list(obj.modifiers):
            try:
                bpy.ops.object.modifier_apply(modifier=modifier.name)
            except RuntimeError as error:
                print(f'  modifier {obj.name}/{modifier.name}: {error}', flush=True)
    for obj in cutters:
        bpy.data.objects.remove(obj, do_unlink=True)

    def join(parts, name):
        parts = [obj for obj in parts if obj.name in bpy.data.objects]
        if not parts:
            return None
        bpy.ops.object.select_all(action='DESELECT')
        for obj in parts:
            obj.select_set(True)
        bpy.context.view_layer.objects.active = parts[0]
        if len(parts) > 1:
            bpy.ops.object.join()
        joined = bpy.context.view_layer.objects.active
        joined.name = name
        bpy.ops.object.select_all(action='DESELECT')
        return joined

    tray_root = bpy.data.objects.get('TrayRoot')
    moving = [obj for obj in bpy.data.objects
              if obj.type == 'MESH' and obj.parent is tray_root and obj.name != 'Disc']
    static = [obj for obj in bpy.data.objects
              if obj.type == 'MESH' and obj.parent is root and obj.name not in CONTROLS]
    body = join(static, 'FZ1_Body')
    tray = join(moving, 'FZ1_Tray')
    if body:
        body.parent = root
    if tray:
        tray.parent = tray_root
    return body, tray


def export(root, path):
    """Ship the console alone - no studio, no cameras, no lights."""
    bpy.ops.object.select_all(action='DESELECT')
    stack = [root]
    while stack:
        obj = stack.pop()
        obj.select_set(True)
        stack.extend(obj.children)
    root.select_set(True)
    bpy.context.view_layer.objects.active = root
    bpy.ops.export_scene.gltf(filepath=str(path), export_format='GLB',
                              use_selection=True, export_animations=True,
                              export_apply=False, export_yup=True)


# --- presentation ----------------------------------------------------------

def studio(engine='eevee', samples=96):
    scene = bpy.context.scene
    engines = [item.identifier for item in
               bpy.types.RenderSettings.bl_rna.properties['engine'].enum_items]
    if engine == 'cycles' and 'CYCLES' in engines:
        scene.render.engine = 'CYCLES'
        scene.cycles.samples = samples
        scene.cycles.use_denoising = True
    else:
        scene.render.engine = next(e for e in engines if 'EEVEE' in e)
        if hasattr(scene, 'eevee'):
            scene.eevee.taa_render_samples = samples
    scene.render.film_transparent = False
    scene.render.resolution_x, scene.render.resolution_y = 1600, 1100
    scene.view_settings.view_transform = 'AgX'
    scene.world = bpy.data.worlds.new('World')
    scene.world.use_nodes = True
    background = scene.world.node_tree.nodes['Background']
    background.inputs['Color'].default_value = (0.030, 0.032, 0.038, 1.0)
    background.inputs['Strength'].default_value = 0.38

    sweep = box('Backdrop', (3.0, 3.0, 0.01), (0, 0.6, -0.006), bevel=0)
    paint(sweep, material('Backdrop', (0.055, 0.058, 0.066), roughness=0.8))

    key = bpy.data.lights.new('Key', 'AREA')
    key.energy, key.size = 34, 1.2
    key_object = bpy.data.objects.new('Key', key)
    key_object.location = (-0.9, -1.1, 1.1)
    key_object.rotation_euler = (math.radians(52), 0, math.radians(-38))
    bpy.context.collection.objects.link(key_object)

    fill = bpy.data.lights.new('Fill', 'AREA')
    fill.energy, fill.size = 10, 1.6
    fill_object = bpy.data.objects.new('Fill', fill)
    fill_object.location = (1.3, -0.9, 0.7)
    fill_object.rotation_euler = (math.radians(70), 0, math.radians(55))
    bpy.context.collection.objects.link(fill_object)

    rim = bpy.data.lights.new('Rim', 'AREA')
    rim.energy, rim.size = 26, 0.9
    rim_object = bpy.data.objects.new('Rim', rim)
    rim_object.location = (0.5, 1.4, 0.8)
    rim_object.rotation_euler = (math.radians(115), 0, math.radians(160))
    bpy.context.collection.objects.link(rim_object)


def framed(name, direction, lens=50, fit=1.45, look_at=(0, 0, 0.045)):
    """Place a camera along `direction` far enough back to hold the whole case."""
    radius = math.sqrt(W * W + D * D + H * H) / 2
    distance = (radius * fit) / math.tan(math.atan(18.0 / lens))
    offset = Vector(direction).normalized() * distance
    return camera(name, tuple(Vector(look_at) + offset), look_at=look_at, lens=lens)


def camera(name, location, look_at=(0, 0, 0.045), lens=85):
    data = bpy.data.cameras.new(name)
    data.lens = lens
    obj = bpy.data.objects.new(name, data)
    obj.location = location
    bpy.context.collection.objects.link(obj)
    direction = Vector(look_at) - Vector(location)
    obj.rotation_euler = direction.to_track_quat('-Z', 'Y').to_euler()
    return obj


def render(views, out_dir, tag=''):
    out_dir.mkdir(parents=True, exist_ok=True)
    scene = bpy.context.scene
    for name, direction, lens in views:
        scene.camera = framed(name, direction, lens=lens)
        scene.render.filepath = str(out_dir / f'fz1-{name}{"-" + tag if tag else ""}.png')
        bpy.ops.render.render(write_still=True)
        print(f'rendered {scene.render.filepath}', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--open-tray', action='store_true', help='model the tray out, with a disc')
    parser.add_argument('--engine', choices=('eevee', 'cycles'), default='eevee')
    parser.add_argument('--samples', type=int, default=96)
    parser.add_argument('--no-render', action='store_true')
    parser.add_argument('--tag', default='', help='suffix for the render filenames')
    parser.add_argument('--glb', default='fz1.glb', help='glTF filename to write')
    parser.add_argument('--disc-label', default=None, metavar='IMAGE',
                        help='PNG or JPG to print on the disc in the drawer')
    arguments = parser.parse_args(sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else [])

    clear_scene()
    root = build(open_tray=arguments.open_tray, disc_label=arguments.disc_label)
    finalise(root)
    export(root, OUT / arguments.glb)
    studio(engine=arguments.engine, samples=arguments.samples)

    bpy.ops.wm.save_as_mainfile(filepath=str(OUT / 'fz1.blend'))
    if not arguments.no_render:
        render([
            ('hero', (-0.75, -1.0, 0.62), 55),
            ('front', (0.0, -1.0, 0.16), 60),
            ('top', (0.0, -0.35, 1.0), 50),
            ('rear', (0.55, 1.0, 0.45), 55),
            ('side', (1.0, -0.15, 0.30), 55),
        ], OUT / 'renders', tag=arguments.tag)
    print('done', flush=True)


if __name__ == '__main__':
    main()
