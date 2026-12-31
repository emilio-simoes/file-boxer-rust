# Installing FileBoxer

Each [release](https://github.com/emilio-simoes/file-boxer-rust/releases) has these packages. All of them include the desktop application and the
`fbox` command. In the commands, replace `<version>` with the version that you downloaded.

| System | File |
|---|---|
| Windows, x64 | `fileboxer-<version>-windows-x64.msi` |
| Debian 12, Ubuntu 24.04 and later, x64 | `fileboxer-<version>-linux-x64.deb` |
| Fedora, x64 | `fileboxer-<version>-linux-x64.rpm` |
| Other Linux systems, x64 | `fileboxer-<version>-linux-x64.flatpak` or `.snap` |
| macOS 11 and later, Apple processors | `fileboxer-<version>-macos-arm64.pkg` |

The packages are not signed, so the systems cannot tell who made them. To check that a file is the one that was published, compare it with `SHA256SUMS`,
in the same release:

```sh
sha256sum --check --ignore-missing SHA256SUMS          # Linux
shasum -a 256 fileboxer-<version>-macos-arm64.pkg   # macOS
```

```powershell
Get-FileHash fileboxer-<version>-windows-x64.msi    # Windows
```

## Windows

Open the file. If Windows shows "Windows protected your PC", choose **More info** and **Run anyway**. Open a new terminal to use `fbox`.

## Linux

The desktop application draws with Vulkan or OpenGL, which all the desktops of the last years have.

```sh
sudo apt install ./fileboxer-<version>-linux-x64.deb
sudo dnf install ./fileboxer-<version>-linux-x64.rpm
flatpak install --user fileboxer-<version>-linux-x64.flatpak
sudo snap install --dangerous fileboxer-<version>-linux-x64.snap
```

`--dangerous` only means that the snap does not come from the store.

In the window, Alt or F10 goes to the menus, and the arrows move in them. Alt and a letter open a menu, such as Alt+F for
the first one in English. In an open menu, type the first letters of an entry to select it, and press Enter.

Flatpak and Snap have another name for the command:

```sh
flatpak run --command=fbox io.github.emilio_simoes.FileBoxer --help
fileboxer.fbox --help
sudo snap alias fileboxer.fbox fbox      # to call it fbox
```

The snap can only use files in the home folder that are not hidden. For removable drives, run `sudo snap connect fileboxer:removable-media`.

## macOS

Open the file. macOS blocks it the first time. Go to **System Settings**, **Privacy & Security**, and choose **Open Anyway**.

macOS has no uninstaller for packages. To remove FileBoxer:

```sh
sudo rm -r /Applications/FileBoxer.app /usr/local/bin/fbox
sudo pkgutil --forget io.github.emilio-simoes.FileBoxer
```

## With the .NET version

Both versions can use the same disks, but not at the same time. In the same computer, the packages for Windows, macOS, Debian, Ubuntu and Fedora cannot
be used together with those of the [.NET version](https://github.com/emilio-simoes/file-boxer-dotnet), because both have a command called `fbox` and
open the same files. Uninstall one before installing the other.
