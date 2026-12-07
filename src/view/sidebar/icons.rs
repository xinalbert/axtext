use crate::theme::Scheme;
use egui::{
    pos2, vec2, Color32, ColorImage, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions,
};
use std::path::Path;

pub(in crate::view) struct Icon {
    name: &'static str,
    png: &'static [u8],
}

macro_rules! icon {
    ($name:literal) => {
        Icon {
            name: $name,
            png: include_bytes!(concat!("../../../assets/file-icons/", $name, ".png")),
        }
    };
}

impl Icon {
    pub(in crate::view) fn file(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        match name.as_str() {
            "cargo.toml" => return icon!("cargo"),
            "cargo.lock" => return icon!("cargo-lock"),
            "readme" | "readme.md" | "readme.txt" | "readme.rst" => return icon!("readme"),
            "license" | "license.md" | "license.txt" | "copying" => return icon!("license"),
            ".gitignore" | ".gitattributes" | ".gitmodules" => return icon!("git"),
            "dockerfile" | "containerfile" => return icon!("docker"),
            "makefile" | "gnumakefile" => return icon!("makefile"),
            _ => {}
        }

        match Path::new(&name).extension().and_then(|ext| ext.to_str()) {
            Some("rs") => icon!("rust"),
            Some("py" | "pyi" | "pyw") => icon!("python"),
            Some("r" | "rmd") => icon!("r"),
            Some("jl") => icon!("julia"),
            Some("ipynb") => icon!("jupyter"),
            Some("c" | "h") => icon!("c"),
            Some("cpp" | "cxx" | "cc" | "hpp") => icon!("cpp"),
            Some("go") => icon!("go"),
            Some("java") => icon!("java"),
            Some("swift") => icon!("swift"),
            Some("sh" | "bash" | "zsh" | "fish") => icon!("bash"),
            Some("js" | "mjs" | "cjs") => icon!("javascript"),
            Some("ts" | "mts" | "cts") => icon!("typescript"),
            Some("jsx") => icon!("javascript-react"),
            Some("tsx") => icon!("typescript-react"),
            Some("html" | "htm") => icon!("html"),
            Some("css") => icon!("css"),
            Some("json" | "jsonc") => icon!("json"),
            Some("yaml" | "yml") => icon!("yaml"),
            Some("toml") => icon!("toml"),
            Some("xml") => icon!("xml"),
            Some("md" | "markdown" | "mdx") => icon!("markdown"),
            Some("txt" | "log" | "fa" | "fasta" | "fna" | "fq" | "fastq") => icon!("text"),
            Some("csv" | "tsv" | "gff" | "gff3" | "gtf" | "bed") => icon!("csv"),
            Some("xls" | "xlsx" | "xlsm" | "ods") => icon!("ms-excel"),
            Some("doc" | "docx" | "odt") => icon!("ms-word"),
            Some("pdf") => icon!("pdf"),
            Some(
                "png" | "jpeg" | "jpg" | "gif" | "svg" | "webp" | "bmp" | "tif" | "tiff" | "ico",
            ) => {
                icon!("image")
            }
            Some("sql" | "db" | "sqlite" | "sqlite3") => icon!("database"),
            Some("zip" | "gz" | "bz2" | "xz" | "tar" | "7z" | "rar" | "tgz") => icon!("zip"),
            Some("ini" | "cfg" | "conf" | "env") => icon!("config"),
            _ => icon!("file"),
        }
    }

    pub(super) fn folder(name: &str, expanded: bool) -> Self {
        match (name.to_ascii_lowercase().as_str(), expanded) {
            ("src" | "source", false) => icon!("folder-src"),
            ("src" | "source", true) => icon!("folder-src-open"),
            ("doc" | "docs", false) => icon!("folder-docs"),
            ("doc" | "docs", true) => icon!("folder-docs-open"),
            ("assets" | "resources", false) => icon!("folder-assets"),
            ("assets" | "resources", true) => icon!("folder-assets-open"),
            ("test" | "tests", false) => icon!("folder-tests"),
            ("test" | "tests", true) => icon!("folder-tests-open"),
            (_, false) => icon!("folder"),
            (_, true) => icon!("folder-open"),
        }
    }

    pub(in crate::view) fn paint(&self, painter: &Painter, center: Pos2, scheme: Scheme) {
        let ctx = painter.ctx();
        let id = Id::unique(("axtext-sidebar-icon", self.name));
        let cached = ctx.data(|data| data.get_temp::<TextureHandle>(id));
        let texture = cached.unwrap_or_else(|| {
            let png = image::load_from_memory_with_format(self.png, image::ImageFormat::Png)
                .expect("bundled file icon is a PNG")
                .into_rgba8();
            let image = ColorImage::from_rgba_unmultiplied(
                [png.width() as usize, png.height() as usize],
                png.as_raw(),
            );
            let texture = ctx.load_texture(self.name, image, TextureOptions::LINEAR);
            ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });

        // The two 32 px tiles each have a 1 px transparent border for filtering.
        let x = if scheme == Scheme::Light { 35.0 } else { 1.0 };
        let uv = Rect::from_min_max(
            pos2(x / 68.0, 1.0 / 34.0),
            pos2((x + 32.0) / 68.0, 33.0 / 34.0),
        );
        painter.image(
            texture.id(),
            Rect::from_center_size(center, vec2(16.0, 16.0)),
            uv,
            Color32::WHITE,
        );
    }
}
