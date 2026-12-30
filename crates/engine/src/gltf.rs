//! Models as glTF 2.0 binary files (`.glb`), for viewers that show a model in the room. Retained
//! submesh runs can be separate, flat named nodes, each referencing its part's shared material
//! and the model's corner attributes. Images are packed once per part. The original
//! material-only mesh is retained when the flat object graph cannot be represented within
//! the writer's bounds.

use serde_json::{Value, json};

use crate::mesh::{MAX_TRIANGLES, Mesh};

/// A part's images for [`write_glb`], each a PNG: its colour, its roughness and metalness (in
/// green and blue, as glTF reads them), and its normal and occlusion (red) maps if it has them.
pub struct GlbPart<'a> {
    pub name: &'a str,
    pub color: &'a [u8],
    pub metallic_roughness: &'a [u8],
    pub normal: Option<&'a [u8]>,
    pub occlusion: Option<&'a [u8]>,
}

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;

/// A model may have two million triangles, even one canonical submesh for every
/// triangle. Bound the additional JSON graph, rather than multiplying memory
/// without a limit. Export the original material-only mesh beyond these bounds.
const MAX_FLAT_SUBMESHES: usize = 8192;
const MAX_FLAT_NAME_BYTES: usize = 4 * 1024 * 1024;

/// The retained flat names need no OBJ-like uniqueness or escaping restriction:
/// glTF names are optional JSON strings and its references use array indices.
/// No original hierarchy or transform can be recovered from these baked corners.
fn glb_flat_runs(mesh: &Mesh, part_count: usize) -> bool {
    if mesh.submeshes.is_empty()
        || mesh.submeshes.len() > MAX_FLAT_SUBMESHES
        || mesh.parts.len() != part_count
        || mesh.triangles.len() > MAX_TRIANGLES
    {
        return false;
    }
    let mut objects = mesh.submeshes.iter().peekable();
    let (mut covered, mut name_bytes) = (0usize, 0usize);
    for (i, part) in mesh.parts.iter().enumerate() {
        let Some(end) = part.first.checked_add(part.count).filter(|&end| end <= mesh.triangles.len()) else {
            return false;
        };
        if part.first != covered || part.count == 0 {
            return false;
        }
        while let Some(object) = objects.next_if(|m| m.part == i) {
            if object.first != covered || object.count == 0 {
                return false;
            }
            let Some(next) = covered.checked_add(object.count).filter(|&next| next <= end) else {
                return false;
            };
            let Some(bytes) = name_bytes.checked_add(object.name.len()).filter(|&n| n <= MAX_FLAT_NAME_BYTES) else {
                return false;
            };
            covered = next;
            name_bytes = bytes;
        }
        if covered != end {
            return false;
        }
    }
    covered == mesh.triangles.len() && objects.next().is_none()
}

/// The file's binary chunk as it is built: its bytes and the views into them.
#[derive(Default)]
struct Bin {
    bytes: Vec<u8>,
    views: Vec<Value>,
}

impl Bin {
    /// `data` as a new view (on a 4-byte boundary), with what it holds for the GPU if anything;
    /// returns the view's index.
    fn view(&mut self, data: &[u8], target: Option<u32>) -> usize {
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
        let mut view = json!({ "buffer": 0, "byteOffset": self.bytes.len(), "byteLength": data.len() });
        if let (Some(t), Some(v)) = (target, view.as_object_mut()) {
            v.insert("target".into(), json!(t));
        }
        self.bytes.extend_from_slice(data);
        self.views.push(view);
        self.views.len() - 1
    }
}

/// The model as a GLB: its baked corner data (texture coordinates turned to glTF's, which run
/// down the image), and each part's material and images (`parts`, by part). Representable
/// retained runs reference their exact segment of the original part's index buffer, with
/// one flat node/mesh per canonical submesh. No attribute or image data is duplicated.
pub fn write_glb(mesh: &Mesh, parts: &[GlbPart<'_>]) -> Vec<u8> {
    let mut bin = Bin::default();
    let mut accessors: Vec<Value> = Vec::new();
    let floats = |values: &mut dyn Iterator<Item = f32>| values.flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
    let count = mesh.vertices.len();
    // the corners' places (with their bounds, as glTF asks), normals and texture coordinates
    let (lo, hi) = mesh.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let positions = bin.view(&floats(&mut mesh.vertices.iter().flat_map(|v| v.position)), Some(ARRAY_BUFFER));
    accessors.push(json!({
        "bufferView": positions, "componentType": FLOAT, "count": count, "type": "VEC3", "min": lo, "max": hi
    }));
    let normals = bin.view(&floats(&mut mesh.vertices.iter().flat_map(|v| v.normal)), Some(ARRAY_BUFFER));
    accessors.push(json!({ "bufferView": normals, "componentType": FLOAT, "count": count, "type": "VEC3" }));
    let uvs = bin.view(&floats(&mut mesh.vertices.iter().flat_map(|v| [v.uv[0], 1.0 - v.uv[1]])), Some(ARRAY_BUFFER));
    accessors.push(json!({ "bufferView": uvs, "componentType": FLOAT, "count": count, "type": "VEC2" }));

    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut texture = |bin: &mut Bin, png: &[u8]| {
        let view = bin.view(png, None);
        images.push(json!({ "bufferView": view, "mimeType": "image/png" }));
        textures.push(json!({ "sampler": 0, "source": images.len() - 1 }));
        json!({ "index": textures.len() - 1 })
    };
    let named = glb_flat_runs(mesh, parts.len());
    let mut objects = mesh.submeshes.iter().peekable();
    let mut materials: Vec<Value> = Vec::new();
    let mut primitives: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    for (i, (part, images_of)) in mesh.parts.iter().zip(parts).enumerate() {
        let Some(end) = part.first.checked_add(part.count) else { continue };
        let triangles = mesh.triangles.get(part.first..end).unwrap_or(&[]);
        if triangles.is_empty() {
            continue;
        }
        // Keep exactly one tightly packed index view for the part, as before.
        // A named run's accessor describes a subrange, not another copy.
        let indices: Vec<u8> = triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
        let view = bin.view(&indices, Some(ELEMENT_ARRAY_BUFFER));
        let mut material = json!({
            "name": images_of.name,
            "pbrMetallicRoughness": {
                "baseColorTexture": texture(&mut bin, images_of.color),
                "metallicRoughnessTexture": texture(&mut bin, images_of.metallic_roughness),
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0,
            },
            "doubleSided": true,
        });
        if let Some(m) = material.as_object_mut() {
            if let Some(png) = images_of.normal {
                m.insert("normalTexture".into(), texture(&mut bin, png));
            }
            if let Some(png) = images_of.occlusion {
                m.insert("occlusionTexture".into(), texture(&mut bin, png));
            }
        }
        materials.push(material);
        let mut primitive = |local_first: usize, count: usize| {
            let mut indices = serde_json::Map::new();
            indices.insert("bufferView".into(), json!(view));
            indices.insert("componentType".into(), json!(UNSIGNED_INT));
            indices.insert("count".into(), json!(count * 3));
            indices.insert("type".into(), json!("SCALAR"));
            if local_first != 0 {
                // 3 u32 corner indices per triangle, tightly packed and 4-byte aligned.
                indices.insert("byteOffset".into(), json!(local_first * 3 * std::mem::size_of::<u32>()));
            }
            accessors.push(Value::Object(indices));
            json!({
                "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
                "indices": accessors.len() - 1,
                "material": materials.len() - 1,
            })
        };
        if named {
            while let Some(object) = objects.next_if(|m| m.part == i) {
                let run = primitive(object.first - part.first, object.count);
                nodes.push(json!({ "mesh": meshes.len(), "name": object.name }));
                meshes.push(json!({ "name": object.name, "primitives": [run] }));
            }
        } else {
            primitives.push(primitive(0, triangles.len()));
        }
    }
    if !named {
        nodes.push(json!({ "mesh": 0, "name": "Model" }));
        meshes.push(json!({ "primitives": primitives }));
    }
    let roots: Vec<usize> = (0..nodes.len()).collect();
    while !bin.bytes.len().is_multiple_of(4) {
        bin.bytes.push(0);
    }
    let document = json!({
        "asset": { "version": "2.0", "generator": "Menrva" },
        "scene": 0,
        "scenes": [{ "nodes": roots }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "textures": textures,
        "images": images,
        "samplers": [{ "magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497 }],
        "accessors": accessors,
        "bufferViews": bin.views,
        "buffers": [{ "byteLength": bin.bytes.len() }],
    });
    let mut text = document.to_string().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    // the header, the JSON chunk, the binary chunk
    let total = 12 + 8 + text.len() + 8 + bin.bytes.len();
    let word = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&word(total));
    out.extend_from_slice(&word(text.len()));
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&text);
    out.extend_from_slice(&word(bin.bytes.len()));
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin.bytes);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::read_obj;

    const TWO: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                       usemtl front\nf 1/1 2/2 3/3\nusemtl back\nf 1/1 3/3 4/4\n";

    /// The file's JSON and binary chunks.
    fn chunks(glb: &[u8]) -> (Value, Vec<u8>) {
        let word = |at: usize| u32::from_le_bytes(glb[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(word(4), 2);
        assert_eq!(word(8), glb.len());
        let json_len = word(12);
        assert_eq!(&glb[16..20], b"JSON");
        assert_eq!(json_len % 4, 0);
        let doc: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        let at = 20 + json_len;
        let bin_len = word(at);
        assert_eq!(&glb[at + 4..at + 8], b"BIN\0");
        assert_eq!(at + 8 + bin_len, glb.len());
        (doc, glb[at + 8..].to_vec())
    }

    const SHARED_OBJECTS: &str = "v -1 -1 0
v 0 -1 0
v -1 0 0
v 0 0 0
v 1 0 0
v 1 2 0
v 0 1 0
vt 0 0
vt 0.25 0
vt 0 0.25
vt 0.5 0.5
vt 0.75 0.5
vt 0.75 1
vt 0.5 0.75
vn 0 0 1
vn 0 1 0
usemtl Shared
o Lower Panel
f 1/1/1 2/2/1 3/3/1
o Tall Fin
f 4/4/2 5/5/2 6/6/2 7/7/2
";

    /// The byte slice described by an actual tightly packed u32/f32 accessor.
    fn accessor_bytes<'a>(doc: &Value, bin: &'a [u8], accessor: &Value, stride: usize) -> &'a [u8] {
        let view = &doc["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let start = view["byteOffset"].as_u64().unwrap() as usize;
        let offset = accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = accessor["count"].as_u64().unwrap() as usize;
        assert_eq!((start + offset) % 4, 0);
        assert!(offset + count * stride <= view["byteLength"].as_u64().unwrap() as usize);
        &bin[start + offset..start + offset + count * stride]
    }

    #[test]
    fn glb_flat_shared_material_objects_reference_exact_existing_index_slices_and_binary() {
        let mesh = read_obj(SHARED_OBJECTS, None).unwrap();
        assert_eq!(mesh.parts.len(), 1);
        assert_eq!(
            mesh.submeshes.iter().map(|m| (m.name.as_str(), m.first, m.count)).collect::<Vec<_>>(),
            [("Lower Panel", 0, 1), ("Tall Fin", 1, 2)]
        );
        let (color, mr, normal, ao) = ([1u8; 5], [2u8; 6], [3u8; 7], [4u8; 9]);
        let parts = [GlbPart {
            name: "Shared",
            color: &color,
            metallic_roughness: &mr,
            normal: Some(&normal),
            occlusion: Some(&ao),
        }];
        let (doc, bin) = chunks(&write_glb(&mesh, &parts));
        let mut legacy = mesh.clone();
        legacy.submeshes.clear();
        let (old_doc, old_bin) = chunks(&write_glb(&legacy, &parts));
        // The material's original index and texture views and every binary byte
        // are identical, even though two independent object nodes are now visible.
        assert_eq!(bin, old_bin);
        for key in ["bufferViews", "buffers", "materials", "images", "textures", "samplers"] {
            assert_eq!(doc[key], old_doc[key], "{key}");
        }
        assert_eq!(doc["images"].as_array().unwrap().len(), 4);
        assert_eq!(doc["materials"].as_array().unwrap().len(), 1);
        assert_eq!(doc["scenes"][0]["nodes"], json!([0, 1]));
        let attrs = json!({ "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 });
        let accessors = doc["accessors"].as_array().unwrap();
        assert_eq!(&accessors[..3], &old_doc["accessors"].as_array().unwrap()[..3]);
        assert_eq!(accessors.len(), 5);
        let positions = accessor_bytes(&doc, &bin, &accessors[0], 12);
        let normals = accessor_bytes(&doc, &bin, &accessors[1], 12);
        let uv = accessor_bytes(&doc, &bin, &accessors[2], 8);
        let floats = |bytes: &[u8]| {
            let (words, tail) = bytes.as_chunks::<4>();
            assert!(tail.is_empty());
            words.iter().map(|&b| f32::from_le_bytes(b).to_bits()).collect::<Vec<_>>()
        };
        for (i, m) in mesh.submeshes.iter().enumerate() {
            assert_eq!(doc["nodes"][i], json!({ "mesh": i, "name": m.name }));
            assert_eq!(doc["meshes"][i]["name"].as_str(), Some(m.name.as_str()));
            let prim = &doc["meshes"][i]["primitives"][0];
            assert_eq!(doc["meshes"][i]["primitives"].as_array().unwrap().len(), 1);
            assert_eq!(prim["attributes"], attrs);
            assert_eq!(prim["material"], 0);
            let indices = &accessors[prim["indices"].as_u64().unwrap() as usize];
            assert_eq!(indices["bufferView"], accessors[3]["bufferView"]);
            assert_eq!(indices["count"].as_u64().unwrap() as usize, m.count * 3);
            assert_eq!(indices["byteOffset"].as_u64().unwrap_or(0) as usize, m.first * 12);
            assert_eq!(indices.get("byteOffset").is_some(), m.first != 0);
            let (words, tail) = accessor_bytes(&doc, &bin, indices, 4).as_chunks::<4>();
            assert!(tail.is_empty());
            let corners: Vec<_> = words.iter().copied().map(u32::from_le_bytes).collect();
            let expected: Vec<_> = mesh.triangles[m.first..m.first + m.count].iter().flatten().copied().collect();
            assert_eq!(corners, expected);
            for k in corners.into_iter().map(|k| k as usize) {
                let v = mesh.vertices[k];
                assert_eq!(floats(&positions[k * 12..k * 12 + 12]), v.position.map(f32::to_bits));
                assert_eq!(floats(&normals[k * 12..k * 12 + 12]), v.normal.map(f32::to_bits));
                assert_eq!(floats(&uv[k * 8..k * 8 + 8]), [v.uv[0].to_bits(), (1.0 - v.uv[1]).to_bits()]);
            }
        }
        // JSON preserves even identical, non-OBJ-representable labels on distinct node IDs.
        let mut duplicate = mesh.clone();
        duplicate.submeshes[0].name = "雪 # panel\nname".into();
        duplicate.submeshes[1].name = duplicate.submeshes[0].name.clone();
        let (d, b) = chunks(&write_glb(&duplicate, &parts));
        assert_eq!(b, bin);
        assert_eq!(
            d["nodes"],
            json!([
                { "mesh": 0, "name": duplicate.submeshes[0].name },
                { "mesh": 1, "name": duplicate.submeshes[1].name },
            ])
        );
        assert_eq!(d["meshes"][0]["primitives"], doc["meshes"][0]["primitives"]);
        assert_eq!(d["meshes"][1]["primitives"], doc["meshes"][1]["primitives"]);
    }

    #[test]
    fn glb_rejects_incomplete_or_over_budget_flat_run_metadata_without_losing_legacy_geometry() {
        let mesh = read_obj(SHARED_OBJECTS, None).unwrap();
        let parts = [GlbPart { name: "Shared", color: &[1], metallic_roughness: &[2], normal: None, occlusion: None }];
        let mut legacy = mesh.clone();
        legacy.submeshes.clear();
        let old = write_glb(&legacy, &parts);
        let mut broken = mesh.clone();
        broken.submeshes[1].first = 0;
        assert!(!glb_flat_runs(&broken, 1));
        assert_eq!(write_glb(&broken, &parts), old);
        let mut missing = mesh.clone();
        missing.submeshes.pop();
        assert!(!glb_flat_runs(&missing, 1));
        assert_eq!(write_glb(&missing, &parts), old);
        assert!(!glb_flat_runs(&mesh, 0));
        let mut names = mesh.clone();
        names.submeshes[0].name = "x".repeat(MAX_FLAT_NAME_BYTES);
        assert!(!glb_flat_runs(&names, 1)); // the second name exceeds the aggregate budget
        assert_eq!(write_glb(&names, &parts), old);

        // A genuinely complete run partition at the exact limit is admitted;
        // adding just one more valid run reaches the deliberate JSON graph bound.
        let mut many = mesh.clone();
        many.triangles = vec![mesh.triangles[0]; MAX_FLAT_SUBMESHES + 1];
        many.parts[0].count = many.triangles.len();
        many.submeshes = (0..many.triangles.len())
            .map(|first| crate::mesh::Submesh { name: "run".into(), part: 0, first, count: 1 })
            .collect();
        assert!(!glb_flat_runs(&many, 1));
        let mut many_legacy = many.clone();
        many_legacy.submeshes.clear();
        assert_eq!(write_glb(&many, &parts), write_glb(&many_legacy, &parts));
        many.submeshes.pop();
        many.triangles.pop();
        many.parts[0].count -= 1;
        assert!(glb_flat_runs(&many, 1));
    }

    #[test]
    fn a_model_writes_as_a_glb_with_a_primitive_and_material_per_part() {
        let mesh = read_obj(TWO, None).unwrap();
        let (color, mr, normal) = (vec![1u8; 5], vec![2u8; 6], vec![3u8; 7]);
        let parts = [
            GlbPart { name: "front", color: &color, metallic_roughness: &mr, normal: Some(&normal), occlusion: None },
            GlbPart { name: "back", color: &color, metallic_roughness: &mr, normal: None, occlusion: None },
        ];
        let (doc, bin) = chunks(&write_glb(&mesh, &parts));
        assert_eq!(doc["asset"]["version"], "2.0");
        assert_eq!(doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize, bin.len());
        // every view inside the binary chunk, on a 4-byte boundary
        for v in doc["bufferViews"].as_array().unwrap() {
            let (o, l) = (v["byteOffset"].as_u64().unwrap() as usize, v["byteLength"].as_u64().unwrap() as usize);
            assert_eq!(o % 4, 0);
            assert!(o + l <= bin.len());
        }
        assert_eq!(doc["scenes"][0]["nodes"], json!([0, 1]));
        assert_eq!(doc["nodes"], json!([{ "mesh": 0, "name": "front" }, { "mesh": 1, "name": "back" }]));
        let prims: Vec<_> = doc["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                assert_eq!(m["primitives"].as_array().unwrap().len(), 1);
                &m["primitives"][0]
            })
            .collect();
        assert_eq!(prims.len(), 2);
        let accessor = |i: &Value| &doc["accessors"][i.as_u64().unwrap() as usize];
        assert_eq!(accessor(&prims[0]["indices"])["count"], 3);
        let position = accessor(&prims[0]["attributes"]["POSITION"]);
        assert_eq!(position["count"].as_u64().unwrap() as usize, mesh.vertices.len());
        assert_eq!(position["max"], json!([1.0, 1.0, 0.0]));
        // the materials and their images: the front has a normal map, the back none
        let front = &doc["materials"][0];
        assert_eq!(front["name"], "front");
        assert!(front["normalTexture"]["index"].is_u64());
        assert!(doc["materials"][1].get("normalTexture").is_none());
        assert_eq!(doc["images"].as_array().unwrap().len(), 5);
        let image = |t: &Value| {
            let source = doc["textures"][t["index"].as_u64().unwrap() as usize]["source"].as_u64().unwrap() as usize;
            let view = &doc["bufferViews"][doc["images"][source]["bufferView"].as_u64().unwrap() as usize];
            let o = view["byteOffset"].as_u64().unwrap() as usize;
            bin[o..o + view["byteLength"].as_u64().unwrap() as usize].to_vec()
        };
        assert_eq!(image(&front["normalTexture"]), normal);
        assert_eq!(image(&front["pbrMetallicRoughness"]["metallicRoughnessTexture"]), mr);
        // texture coordinates running down the image: the first corner's v 0 is 1
        let uv = accessor(&prims[0]["attributes"]["TEXCOORD_0"]);
        let view = &doc["bufferViews"][uv["bufferView"].as_u64().unwrap() as usize];
        let o = view["byteOffset"].as_u64().unwrap() as usize;
        let v0 = f32::from_le_bytes(bin[o + 4..o + 8].try_into().unwrap());
        let first = mesh.vertices[0].uv[1];
        assert!((v0 - (1.0 - first)).abs() < 1e-6);
    }
}
