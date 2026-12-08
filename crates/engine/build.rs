fn main() {
    // Taskbar, Task Manager and the Apps list show FileDescription instead of "open-gg.exe".
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../../assets/opengg.ico")
        .set("FileDescription", "OpenGG engine — Open source Sonar replacement")
        .set("ProductName", "OpenGG")
        .set("CompanyName", "OpenGG");
    r.compile().expect("Windows resources");
}
