"""Generate Blender-exported OBJ fixtures for obj2gltf-rs parity tests.

Run through the Blender MCP server (interactive Blender) by executing this file
and calling ``generate_corpus()``, or headless with:

    blender --background --factory-startup --python scripts/blender/generate_corpus.py -- [--include-large] [--only NAME]

All generated files stay under ``tests/fixtures/blender-*`` in this repository.
The script only touches datablocks it creates and restores the original selection.
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
import sys
from pathlib import Path

import bpy

REPO_ROOT = Path(__file__).resolve().parents[2]
FIXTURES_ROOT = (REPO_ROOT / "tests" / "fixtures").resolve()


def _reset_case_dir(path: Path) -> Path:
    path = path.resolve()
    if path.parent != FIXTURES_ROOT:
        raise RuntimeError(f"refusing to write outside {FIXTURES_ROOT}: {path}")
    shutil.rmtree(path, ignore_errors=True)
    path.mkdir(parents=True)
    return path


def _require_new_name(collection, name: str) -> None:
    if collection.get(name) is not None:
        raise RuntimeError(
            f"Blender already has a datablock named {name!r}; close the file or free that name"
        )


class CaseBuilder:
    def __init__(self, name: str) -> None:
        self.name = name
        self.dir = _reset_case_dir(FIXTURES_ROOT / name)
        self.objects: list[bpy.types.Object] = []
        self.meshes: list[bpy.types.Mesh] = []
        self.materials: list[bpy.types.Material] = []
        self.images: list[bpy.types.Image] = []
        self._saved_selection: list[bpy.types.Object] = []
        self._saved_active: bpy.types.Object | None = None

    def __enter__(self) -> "CaseBuilder":
        if bpy.context.mode != "OBJECT":
            raise RuntimeError("switch Blender to Object Mode before generating fixtures")
        view_layer = bpy.context.view_layer
        self._saved_selection = [obj for obj in view_layer.objects if obj.select_get()]
        self._saved_active = view_layer.objects.active
        return self

    def __exit__(self, exc_type, exc, tb) -> bool:
        for obj in reversed(self.objects):
            try:
                bpy.data.objects.remove(obj, do_unlink=True)
            except ReferenceError:
                pass
        for mesh in reversed(self.meshes):
            try:
                if mesh.users == 0:
                    bpy.data.meshes.remove(mesh)
            except ReferenceError:
                pass
        for material in reversed(self.materials):
            try:
                if material.users == 0:
                    bpy.data.materials.remove(material)
            except ReferenceError:
                pass
        for image in reversed(self.images):
            try:
                if image.users == 0:
                    bpy.data.images.remove(image)
            except ReferenceError:
                pass
        view_layer = bpy.context.view_layer
        for obj in self._saved_selection:
            try:
                if obj.name in view_layer.objects:
                    obj.select_set(True)
            except ReferenceError:
                pass
        active = self._saved_active
        try:
            view_layer.objects.active = active if active is not None and active.name in view_layer.objects else None
        except ReferenceError:
            view_layer.objects.active = None
        return False

    def new_image(
        self,
        name: str,
        relative_path: str,
        *,
        width: int = 4,
        height: int = 4,
        pixel_fn,
        file_format: str = "PNG",
        alpha: bool = True,
        non_color: bool = False,
    ) -> bpy.types.Image:
        path = self.dir / relative_path
        path.parent.mkdir(parents=True, exist_ok=True)
        _require_new_name(bpy.data.images, name)
        image = bpy.data.images.new(name, width=width, height=height, alpha=alpha)
        if non_color:
            image.colorspace_settings.name = "Non-Color"
        pixels: list[float] = []
        for y in range(height):
            for x in range(width):
                r, g, b, a = pixel_fn(x, y, width, height)
                pixels.extend((r, g, b, a if alpha else 1.0))
        image.pixels = pixels
        image.filepath_raw = str(path)
        image.file_format = file_format
        image.save()
        self.images.append(image)
        return image

    def new_material(
        self,
        name: str,
        *,
        base_color: tuple[float, float, float] | None = None,
        texture: bpy.types.Image | None = None,
        texture_alpha: bool = False,
        alpha: float | None = None,
        normal: bpy.types.Image | None = None,
    ) -> bpy.types.Material:
        _require_new_name(bpy.data.materials, name)
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        self.materials.append(material)
        nodes = material.node_tree.nodes
        links = material.node_tree.links
        bsdf = nodes["Principled BSDF"]
        if base_color is not None:
            bsdf.inputs["Base Color"].default_value = (*base_color, 1.0)
        if texture is not None:
            tex_node = nodes.new("ShaderNodeTexImage")
            tex_node.image = texture
            links.new(bsdf.inputs["Base Color"], tex_node.outputs["Color"])
            if texture_alpha:
                links.new(bsdf.inputs["Alpha"], tex_node.outputs["Alpha"])
        if alpha is not None:
            bsdf.inputs["Alpha"].default_value = alpha
        if normal is not None:
            normal_tex = nodes.new("ShaderNodeTexImage")
            normal_tex.image = normal
            normal_map = nodes.new("ShaderNodeNormalMap")
            links.new(normal_tex.outputs["Color"], normal_map.inputs["Color"])
            links.new(normal_map.outputs["Normal"], bsdf.inputs["Normal"])
        return material

    def new_mesh(
        self,
        name: str,
        verts: list[tuple[float, float, float]],
        faces: list[tuple[int, ...]],
        *,
        face_uvs: list[list[tuple[float, float]]] | None = None,
        smooth: bool = False,
        materials: list[bpy.types.Material] | None = None,
        face_materials: list[int] | None = None,
    ) -> bpy.types.Mesh:
        _require_new_name(bpy.data.meshes, name)
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(verts, [], faces)
        mesh.update()
        self.meshes.append(mesh)
        if face_uvs is not None:
            uv_layer = mesh.uv_layers.new(name="UVMap")
            for polygon, polygon_uvs in zip(mesh.polygons, face_uvs):
                for loop_index, uv in zip(polygon.loop_indices, polygon_uvs):
                    uv_layer.data[loop_index].uv = uv
        if materials is not None:
            for material in materials:
                mesh.materials.append(material)
        if face_materials is not None:
            for polygon, material_index in zip(mesh.polygons, face_materials):
                polygon.material_index = material_index
        if smooth:
            for polygon in mesh.polygons:
                polygon.use_smooth = True
        return mesh

    def add_object(
        self,
        name: str,
        mesh: bpy.types.Mesh,
        *,
        location: tuple[float, float, float] = (0.0, 0.0, 0.0),
        rotation: tuple[float, float, float] = (0.0, 0.0, 0.0),
        scale: tuple[float, float, float] = (1.0, 1.0, 1.0),
    ) -> bpy.types.Object:
        _require_new_name(bpy.data.objects, name)
        obj = bpy.data.objects.new(name, mesh)
        self.objects.append(obj)
        bpy.context.scene.collection.objects.link(obj)
        obj.location = location
        obj.rotation_euler = rotation
        obj.scale = scale
        return obj

    def export(self, stem: str, **options) -> Path:
        obj_path = self.dir / f"{stem}.obj"
        view_layer = bpy.context.view_layer
        for obj in view_layer.objects:
            obj.select_set(False)
        for obj in self.objects:
            obj.select_set(True)
        view_layer.objects.active = self.objects[0]
        kwargs = {
            "filepath": str(obj_path),
            "export_selected_objects": True,
            "path_mode": "RELATIVE",
            "export_materials": True,
        }
        kwargs.update(options)
        bpy.ops.wm.obj_export(**kwargs)
        return obj_path


def quad_uvs() -> list[tuple[float, float]]:
    return [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]


def tri_uvs() -> list[tuple[float, float]]:
    return [(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]


def cube_geometry(
    size: tuple[float, float, float] = (1.0, 1.0, 1.0),
) -> tuple[list[tuple[float, float, float]], list[tuple[int, ...]], list[list[tuple[float, float]]]]:
    sx, sy, sz = (value / 2.0 for value in size)
    verts = [
        (-sx, -sy, -sz),
        (sx, -sy, -sz),
        (sx, sy, -sz),
        (-sx, sy, -sz),
        (-sx, -sy, sz),
        (sx, -sy, sz),
        (sx, sy, sz),
        (-sx, sy, sz),
    ]
    faces = [
        (0, 3, 2, 1),
        (4, 5, 6, 7),
        (0, 1, 5, 4),
        (1, 2, 6, 5),
        (2, 3, 7, 6),
        (0, 4, 7, 3),
    ]
    return verts, faces, [quad_uvs() for _ in faces]


def pentagonal_prism_geometry():
    sides = 5
    radius = 0.7
    half = 0.5
    verts = []
    for z in (-half, half):
        for i in range(sides):
            angle = 2.0 * math.pi * i / sides
            verts.append((radius * math.cos(angle), radius * math.sin(angle), z))
    bottom = tuple(reversed(range(sides)))
    top = tuple(range(sides, sides * 2))
    faces = [bottom, top]
    face_uvs = [
        [(0.5 + 0.5 * math.cos(2.0 * math.pi * i / sides), 0.5 + 0.5 * math.sin(2.0 * math.pi * i / sides)) for i in reversed(range(sides))],
        [(0.5 + 0.5 * math.cos(2.0 * math.pi * i / sides), 0.5 + 0.5 * math.sin(2.0 * math.pi * i / sides)) for i in range(sides)],
    ]
    for i in range(sides):
        j = (i + 1) % sides
        faces.append((i, j, sides + j, sides + i))
        face_uvs.append([(i / sides, 0.0), ((i + 1) / sides, 0.0), ((i + 1) / sides, 1.0), (i / sides, 1.0)])
    return verts, faces, face_uvs


def octahedron_geometry():
    verts = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
    faces = [
        (0, 2, 4),
        (0, 4, 3),
        (1, 4, 2),
        (1, 3, 4),
        (0, 5, 2),
        (0, 3, 5),
        (1, 2, 5),
        (1, 5, 3),
    ]
    return verts, faces, [tri_uvs() for _ in faces]


def plane_geometry():
    verts = [(-0.5, -0.5, 0.0), (0.5, -0.5, 0.0), (0.5, 0.5, 0.0), (-0.5, 0.5, 0.0)]
    faces = [(0, 1, 2, 3)]
    return verts, faces, [quad_uvs()]


def concave_shapes_geometry():
    verts = [
        (0.0, 0.0, 0.0),
        (2.0, 0.0, 0.0),
        (2.0, 1.0, 0.0),
        (1.0, 1.0, 0.0),
        (1.0, 2.0, 0.0),
        (0.0, 2.0, 0.0),
        (4.0, 0.0, 0.0),
        (5.0, 0.0, 0.0),
        (5.0, 1.0, 0.0),
        (4.0, 1.0, 0.0),
        (7.0, 0.0, 0.0),
        (8.0, 0.0, 0.0),
        (7.0, 1.0, 0.0),
    ]
    faces = [
        (0, 1, 2, 3, 4, 5),
        (6, 7, 8, 9),
        (10, 11, 12),
    ]
    face_uvs = [
        [(0.0, 0.0), (1.0, 0.0), (1.0, 0.5), (0.5, 0.5), (0.5, 1.0), (0.0, 1.0)],
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)],
    ]
    return verts, faces, face_uvs


def grid_geometry(cols: int, rows: int):
    step = 0.01
    ox = -(cols - 1) * step / 2.0
    oy = -(rows - 1) * step / 2.0
    verts = []
    uvs = []
    for y in range(rows):
        for x in range(cols):
            verts.append((ox + x * step, oy + y * step, 0.0))
            uvs.append((x / (cols - 1), y / (rows - 1)))
    faces = []
    face_uvs = []
    for y in range(rows - 1):
        for x in range(cols - 1):
            i = y * cols + x
            face = (i, i + 1, i + cols + 1, i + cols)
            faces.append(face)
            face_uvs.append([uvs[index] for index in face])
    return verts, faces, face_uvs


def checker_pixel(x: int, y: int, _w: int, _h: int):
    if (x // 2 + y // 2) % 2 == 0:
        return (0.9, 0.2, 0.1, 1.0)
    return (0.1, 0.5, 0.8, 1.0)


def alpha_pixel(x: int, y: int, _w: int, _h: int):
    return (0.8, 0.3, 0.2, 0.0 if (x + y) % 2 == 0 else 1.0)


def jpeg_pixel(x: int, y: int, _w: int, _h: int):
    if (x + y) % 2 == 0:
        return (0.85, 0.55, 0.15, 1.0)
    return (0.15, 0.25, 0.65, 1.0)


def flat_normal_pixel(_x: int, _y: int, _w: int, _h: int):
    return (0.5, 0.5, 1.0, 1.0)


def add_cube_scene(case: CaseBuilder, material_name: str = "BasicMaterial", base_color=(0.75, 0.35, 0.15)):
    verts, faces, face_uvs = cube_geometry()
    material = case.new_material(material_name, base_color=base_color)
    mesh = case.new_mesh("CubeMesh", verts, faces, face_uvs=face_uvs, materials=[material])
    case.add_object("BasicCube", mesh)


def add_two_object_scene(case: CaseBuilder):
    red = case.new_material("RedMaterial", base_color=(0.8, 0.15, 0.1))
    blue = case.new_material("BlueMaterial", base_color=(0.1, 0.25, 0.8))
    cube_verts, cube_faces, cube_uvs = cube_geometry((1.0, 1.0, 1.0))
    cube_mesh = case.new_mesh("CubeMesh", cube_verts, cube_faces, face_uvs=cube_uvs, materials=[red])
    case.add_object("RedCube", cube_mesh, location=(-1.2, 0.0, 0.5), rotation=(0.0, 0.0, 0.35))
    prism_verts, prism_faces, prism_uvs = pentagonal_prism_geometry()
    prism_mesh = case.new_mesh("PrismMesh", prism_verts, prism_faces, face_uvs=prism_uvs, materials=[blue])
    case.add_object("BluePrism", prism_mesh, location=(1.2, 0.0, 0.5), rotation=(0.0, 0.0, -0.25), scale=(1.0, 0.8, 1.0))


def add_textured_scene(case: CaseBuilder, jpeg: bool = False):
    if jpeg:
        texture = case.new_image(
            "JpegTexture",
            "textures/checker.jpg",
            pixel_fn=jpeg_pixel,
            file_format="JPEG",
            alpha=False,
        )
        material = case.new_material("JpegMaterial", texture=texture)
    else:
        texture = case.new_image("CheckerTexture", "textures/checker.png", pixel_fn=checker_pixel)
        normal = case.new_image(
            "NormalTexture",
            "textures/normal.png",
            pixel_fn=flat_normal_pixel,
            non_color=True,
        )
        material = case.new_material("TexturedMaterial", texture=texture, normal=normal)
    verts, faces, face_uvs = plane_geometry()
    mesh = case.new_mesh("PlaneMesh", verts, faces, face_uvs=face_uvs, materials=[material])
    case.add_object("TexturedPlane", mesh)


def generate_blender_basic() -> None:
    with CaseBuilder("blender-basic") as case:
        add_cube_scene(case)
        case.export("blender-basic")


def generate_blender_triangulated() -> None:
    with CaseBuilder("blender-triangulated") as case:
        material = case.new_material("TriMaterial", base_color=(0.15, 0.6, 0.7))
        verts, faces, face_uvs = pentagonal_prism_geometry()
        mesh = case.new_mesh("PrismMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object("TriPrism", mesh)
        case.export("blender-triangulated", export_triangulated_mesh=True)


def generate_blender_no_attrs() -> None:
    with CaseBuilder("blender-no-attrs") as case:
        verts, faces, face_uvs = cube_geometry((1.0, 2.0, 0.5))
        material = case.new_material("NoAttrMaterial", base_color=(0.4, 0.55, 0.3))
        mesh = case.new_mesh("NoAttrMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object("NoAttrCube", mesh, location=(0.25, -0.5, 1.0))
        case.export("blender-no-attrs", export_uv=False, export_normals=False)


def generate_blender_axis() -> None:
    with CaseBuilder("blender-axis") as case:
        verts, faces, face_uvs = cube_geometry((1.0, 2.0, 3.0))
        material = case.new_material("AxisMaterial", base_color=(0.6, 0.4, 0.8))
        mesh = case.new_mesh("AxisMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object("AxisBox", mesh, location=(0.25, -0.5, 1.0))
        case.export("blender-axis", forward_axis="Y", up_axis="Z")


def generate_blender_textured() -> None:
    with CaseBuilder("blender-textured") as case:
        add_textured_scene(case)
        case.export("blender-textured")


def generate_blender_jpeg() -> None:
    with CaseBuilder("blender-jpeg") as case:
        add_textured_scene(case, jpeg=True)
        case.export("blender-jpeg")


def generate_blender_alpha() -> None:
    with CaseBuilder("blender-alpha") as case:
        texture = case.new_image("AlphaTexture", "textures/alpha.png", pixel_fn=alpha_pixel)
        material = case.new_material("AlphaMaterial", texture=texture, texture_alpha=True)
        verts, faces, face_uvs = plane_geometry()
        mesh = case.new_mesh("AlphaMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object("AlphaPlane", mesh)
        case.export("blender-alpha")


def generate_blender_transparency_check() -> None:
    with CaseBuilder("blender-transparency-check") as case:
        texture = case.new_image("AlphaOnlyTexture", "textures/alpha.png", pixel_fn=alpha_pixel)
        material = case.new_material("AlphaOnlyMaterial", texture=texture)
        verts, faces, face_uvs = plane_geometry()
        mesh = case.new_mesh("AlphaOnlyMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object("AlphaOnlyPlane", mesh)
        case.export("blender-transparency-check")


def generate_blender_multimat() -> None:
    with CaseBuilder("blender-multimat") as case:
        red = case.new_material("MultiRed", base_color=(0.85, 0.1, 0.1))
        blue = case.new_material("MultiBlue", base_color=(0.1, 0.2, 0.85), alpha=0.5)
        verts, faces, face_uvs = cube_geometry()
        mesh = case.new_mesh(
            "MultiMatMesh",
            verts,
            faces,
            face_uvs=face_uvs,
            materials=[red, blue],
            face_materials=[0, 1, 0, 1, 0, 1],
        )
        case.add_object("MultiMatCube", mesh)
        case.export("blender-multimat")


def generate_blender_objects() -> None:
    with CaseBuilder("blender-objects") as case:
        add_two_object_scene(case)
        case.export("blender-objects")


def generate_blender_groups() -> None:
    with CaseBuilder("blender-groups") as case:
        add_two_object_scene(case)
        case.export(
            "blender-groups",
            export_object_groups=True,
            export_material_groups=True,
        )


def generate_blender_ngons() -> None:
    with CaseBuilder("blender-ngons") as case:
        material = case.new_material("NgonMaterial", base_color=(0.35, 0.7, 0.45))
        verts, faces, face_uvs = concave_shapes_geometry()
        mesh = case.new_mesh("NgonMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object("ConcaveAndNgon", mesh)
        case.export("blender-ngons")


def generate_blender_names() -> None:
    with CaseBuilder("blender-names") as case:
        long_object_name = "Long Blender Object Name With Spaces (variant 01) and Extra Words Over Limit"
        long_material_name = "Long Blender Material Name With Spaces (copy) and Extra Words Over Limit"
        verts, faces, face_uvs = cube_geometry()
        material = case.new_material(long_material_name, base_color=(0.55, 0.45, 0.25))
        mesh = case.new_mesh("NamesMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object(long_object_name, mesh)
        case.export("blender-names")


def generate_blender_smooth() -> None:
    with CaseBuilder("blender-smooth") as case:
        material = case.new_material("SmoothMaterial", base_color=(0.45, 0.45, 0.8))
        verts, faces, face_uvs = octahedron_geometry()
        mesh = case.new_mesh("SmoothMesh", verts, faces, face_uvs=face_uvs, smooth=True, materials=[material])
        case.add_object("SmoothOctahedron", mesh)
        case.export("blender-smooth")


def generate_blender_malformed_truncated_face() -> None:
    with CaseBuilder("blender-malformed-truncated-face") as case:
        add_cube_scene(case)
        obj_path = case.export("blender-malformed-truncated-face")
    lines = obj_path.read_text(encoding="utf-8").splitlines()
    for index, line in enumerate(lines):
        if line.startswith("f "):
            lines[index] = " ".join(line.split()[:3])
            break
    obj_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def generate_blender_malformed_out_of_range() -> None:
    with CaseBuilder("blender-malformed-out-of-range") as case:
        add_cube_scene(case)
        obj_path = case.export("blender-malformed-out-of-range")
    lines = obj_path.read_text(encoding="utf-8").splitlines()
    for index, line in enumerate(lines):
        if line.startswith("f "):
            tokens = line.split()
            parts = tokens[-1].split("/")
            parts[0] = "9999"
            tokens[-1] = "/".join(parts)
            lines[index] = " ".join(tokens)
            break
    obj_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def generate_blender_malformed_missing_mtl() -> None:
    with CaseBuilder("blender-malformed-missing-mtl") as case:
        add_cube_scene(case)
        obj_path = case.export("blender-malformed-missing-mtl")
    (obj_path.parent / f"{obj_path.stem}.mtl").unlink()


def generate_blender_malformed_missing_texture() -> None:
    with CaseBuilder("blender-malformed-missing-texture") as case:
        add_textured_scene(case)
        case.export("blender-malformed-missing-texture")
    shutil.rmtree(FIXTURES_ROOT / "blender-malformed-missing-texture" / "textures")


def generate_blender_malformed_corrupt_png() -> None:
    with CaseBuilder("blender-malformed-corrupt-png") as case:
        add_textured_scene(case)
        case.export("blender-malformed-corrupt-png")
    (FIXTURES_ROOT / "blender-malformed-corrupt-png" / "textures" / "checker.png").write_bytes(
        b"not a png\x00\x01\x02"
    )


def generate_blender_malformed_corrupt_jpeg() -> None:
    with CaseBuilder("blender-malformed-corrupt-jpeg") as case:
        add_textured_scene(case, jpeg=True)
        case.export("blender-malformed-corrupt-jpeg")
    (FIXTURES_ROOT / "blender-malformed-corrupt-jpeg" / "textures" / "checker.jpg").write_bytes(
        b"not a jpeg\x00\x01\x02"
    )


def generate_blender_malformed_zero_area() -> None:
    with CaseBuilder("blender-malformed-zero-area") as case:
        add_cube_scene(case)
        obj_path = case.export("blender-malformed-zero-area")
    with obj_path.open("a", encoding="utf-8") as handle:
        handle.write("f 1/1/1 1/1/1 2/2/1\n")


def generate_blender_malformed_duplicate_names() -> None:
    with CaseBuilder("blender-malformed-duplicate-names") as case:
        add_two_object_scene(case)
        obj_path = case.export("blender-malformed-duplicate-names")
    lines = []
    for line in obj_path.read_text(encoding="utf-8").splitlines():
        if line.startswith("o "):
            line = "o DuplicateNode"
        elif line.startswith("usemtl "):
            line = "usemtl DuplicateMaterial"
        lines.append(line)
    obj_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    mtl_path = obj_path.with_suffix(".mtl")
    mtl_lines = []
    for line in mtl_path.read_text(encoding="utf-8").splitlines():
        if line.startswith("newmtl "):
            line = "newmtl DuplicateMaterial"
        mtl_lines.append(line)
    mtl_path.write_text("\n".join(mtl_lines) + "\n", encoding="utf-8")


def generate_blender_large_u32() -> None:
    with CaseBuilder("blender-large-u32") as case:
        cols, rows = 257, 256
        verts, faces, face_uvs = grid_geometry(cols, rows)
        material = case.new_material("LargeMaterial", base_color=(0.4, 0.6, 0.8))
        mesh = case.new_mesh("LargeGridMesh", verts, faces, face_uvs=face_uvs, materials=[material])
        case.add_object("LargeGrid", mesh)
        case.export("blender-large-u32")


CASES = {
    "blender-basic": generate_blender_basic,
    "blender-triangulated": generate_blender_triangulated,
    "blender-no-attrs": generate_blender_no_attrs,
    "blender-axis": generate_blender_axis,
    "blender-textured": generate_blender_textured,
    "blender-jpeg": generate_blender_jpeg,
    "blender-alpha": generate_blender_alpha,
    "blender-transparency-check": generate_blender_transparency_check,
    "blender-multimat": generate_blender_multimat,
    "blender-objects": generate_blender_objects,
    "blender-groups": generate_blender_groups,
    "blender-ngons": generate_blender_ngons,
    "blender-names": generate_blender_names,
    "blender-smooth": generate_blender_smooth,
    "blender-malformed-truncated-face": generate_blender_malformed_truncated_face,
    "blender-malformed-out-of-range": generate_blender_malformed_out_of_range,
    "blender-malformed-missing-mtl": generate_blender_malformed_missing_mtl,
    "blender-malformed-missing-texture": generate_blender_malformed_missing_texture,
    "blender-malformed-corrupt-png": generate_blender_malformed_corrupt_png,
    "blender-malformed-corrupt-jpeg": generate_blender_malformed_corrupt_jpeg,
    "blender-malformed-zero-area": generate_blender_malformed_zero_area,
    "blender-malformed-duplicate-names": generate_blender_malformed_duplicate_names,
    "blender-large-u32": generate_blender_large_u32,
}

LARGE_CASES = {"blender-large-u32"}


def generate_corpus(only: list[str] | None = None, include_large: bool = False) -> dict[str, object]:
    selected = list(CASES) if not only else list(only)
    unknown = [name for name in selected if name not in CASES]
    if unknown:
        raise ValueError(f"unknown case(s): {', '.join(unknown)}")
    if not only and not include_large:
        selected = [name for name in selected if name not in LARGE_CASES]
    generated = []
    for name in selected:
        if name in LARGE_CASES and not include_large and only:
            raise ValueError(f"{name} requires --include-large")
        CASES[name]()
        generated.append(name)
    return {"fixtures_root": str(FIXTURES_ROOT), "generated": generated}


def main() -> None:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", action="append", default=[], help="generate only the named case (repeatable)")
    parser.add_argument("--include-large", action="store_true", help="also generate the ignored >65k-vertex case")
    args = parser.parse_args(argv)
    summary = generate_corpus(only=args.only or None, include_large=args.include_large)
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
