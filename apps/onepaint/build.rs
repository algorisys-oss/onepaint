//! Windows: put the icon and version details in the exe.

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/icons/onepaint.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/onepaint.ico").set("ProductName", "onepaint").set("FileDescription", "onepaint");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no icon in the exe: {e}");
        }
    }
}
