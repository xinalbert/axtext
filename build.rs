fn main() {
    println!("cargo:rerun-if-changed=assets/app-icon/axtext.ico");
    println!("cargo:rerun-if-changed=assets/app-icon/axtext.rc");
    embed_resource::compile(
        "assets/app-icon/axtext.rc",
        embed_resource::ParamsIncludeDirs(["assets/app-icon"]),
    )
    .manifest_required()
    .expect("embed the axtext icon in the Windows executable");
}
