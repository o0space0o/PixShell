# Build the PixShell Store bundle

The bundle contains native Windows 11 x64 and ARM64 packages. Install both MSVC target toolchains, their matching Rust targets, and a Windows SDK with MakeAppx. The manifest declares the desktop Visual C++ framework dependency. Live PixShell uses the system Evergreen WebView2 Runtime.

Copy the package identity name, publisher, and publisher display name exactly from **Product management → Product identity** in Partner Center. Enter those values when running the script. For an update, pass the highest package version already accepted for the product as `PreviousPackageVersion`. Keep the existing application ID and select a higher package version with a zero revision. The application version shown in PixShell is independent of the four-part Store package version.

```powershell
& './Tools/Build Store package.ps1' `
    -IdentityName '<Partner Center package identity name>' `
    -Publisher '<Partner Center publisher>' `
    -PublisherDisplayName '<Partner Center publisher display name>' `
    -PackageVersion '<new four-part Store package version>' `
    -PreviousPackageVersion '<highest accepted version for an existing listing>'
```

Omit `PreviousPackageVersion` for a new product. `ApplicationId` defaults to `App`. Add `EnableLiveWeb` when testing a build against the verified official PixShell website. The script prints the bundle path in `target/Store` and verifies both package identities and executable architectures by unpacking the result.

The generated bundle is unsigned. Use a distinct test identity and trusted test signature for sideloading in a clean test environment. Test on native ARM64 and x64 devices, including the graphics, shortcuts, guide, and Live PixShell. Verify update behavior through a Partner Center flight when replacing an already installed product. Microsoft signs the Store release after certification.
