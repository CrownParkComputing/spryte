// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// The whole of the app shell's code. winit, inside the Rust library, calls
// UIApplicationMain itself and owns the window; this only hands it the process.

extern int spryte_main(void);

int main(int argc, char *argv[]) {
    (void)argc;
    (void)argv;
    return spryte_main();
}
