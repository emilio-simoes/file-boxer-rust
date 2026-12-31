# Publishing

How to make a release, and how to publish it in each place. The first time in each place needs some preparation, which is done only once.

| Place | What | How, after the preparation |
|---|---|---|
| [GitHub](#a-release) | All the packages | The Package workflow |
| [crates.io](#cratesio) | The library | The Publish workflow |
| [Snap Store](#snap-store) | The snap | The Package workflow |
| [Launchpad](#launchpad) | A PPA for Ubuntu | Two commands in your computer |
| [Flathub](#flathub) | The Flatpak | By hand, in another repository |

## A release

1. Change `version` in `Cargo.toml`, in `[workspace.package]` and in the `fileboxer` dependency. Run `cargo check`, which updates `Cargo.lock`.
2. When that is in `main`, create the release:

   ```sh
   gh release create v1.0.0 --title "FileBoxer 1.0.0" --generate-notes
   ```

3. Run the workflows with the tag. Package builds, tests and adds the packages to the release:

   ```sh
   gh workflow run package.yml -f tag=v1.0.0
   gh workflow run publish.yml -f tag=v1.0.0
   ```

## crates.io

A version in crates.io can never be replaced or deleted, only [yanked](https://doc.rust-lang.org/cargo/commands/cargo-yank.html), so check the result
of `cargo publish --package fileboxer --dry-run` first.

**The first version** is published from your computer, because the crate must exist before crates.io can trust the workflow:

1. In [crates.io](https://crates.io/settings/profile), confirm your email address.
2. In [API Tokens](https://crates.io/settings/tokens), create a token that expires soon, with the scope `publish-new`.
3. In the tag of the release, with nothing changed:

   ```sh
   cargo login              # asks for the token
   cargo publish --package fileboxer
   cargo logout
   ```

4. Delete the token in crates.io.

**For the next ones**, the workflow does not need any secret:

1. In the page of the crate, open **Settings**, **Trusted Publishing**, and add GitHub: the owner `emilio-simoes`, the repository `file-boxer-rust`, the
   workflow `publish.yml` and the environment `crates-io`.
2. In the settings of the GitHub repository, open **Environments** and create `crates-io`. There you can also ask for your approval each time.

## Snap Store

1. Register the name with the account of [snapcraft.io](https://snapcraft.io):

   ```sh
   sudo snap install snapcraft --classic
   snapcraft login
   snapcraft register fileboxer
   ```

2. Publish the first version by hand, with the snap of the release. Start with the `edge` channel, which only gets to who asks for it:

   ```sh
   snapcraft upload --release=edge fileboxer-1.0.0-linux-x64.snap
   sudo snap install fileboxer --edge
   ```

   The store checks the snap by itself. If everything works, give it to everybody:

   ```sh
   snapcraft status fileboxer               # shows the revision
   snapcraft release fileboxer <revision> stable
   ```

3. In the page of the snap in snapcraft.io, add the images of `docs/images` and choose a category.
4. To let the Package workflow publish the next versions, create credentials that only work for this snap, and save them in GitHub:

   ```sh
   snapcraft export-login --snaps=fileboxer --acls=package_access,package_push,package_update,package_release credentials.txt
   gh secret set SNAPCRAFT_STORE_CREDENTIALS < credentials.txt
   gh variable set SNAP_STORE --body true
   rm credentials.txt
   ```

   They expire after some time. When that happens, repeat this step.

`home` works without asking. For `removable-media`, users run `sudo snap connect fileboxer:removable-media`.

## Launchpad

Launchpad does not receive packages. It receives the source, signed by you, and builds it without network. Therefore the source package includes the crates
and the Rust compiler, because the ones of Ubuntu are older than GPUI needs.

**Once:**

1. Create a key with the email address of your Launchpad account, if you do not have one, and send it to the server of Ubuntu:

   ```sh
   gpg --full-generate-key
   gpg --list-secret-keys --keyid-format=long
   gpg --keyserver keyserver.ubuntu.com --send-keys <key>
   ```

2. In `https://launchpad.net/~<user>/+editpgpkeys`, add the fingerprint that `gpg --fingerprint` shows. Launchpad sends an encrypted message with a link:
   save its text to a file, and `gpg --decrypt <file>` shows it.
3. Sign the [code of conduct](https://launchpad.net/codeofconduct).
4. In `https://launchpad.net/~<user>`, choose **Create a new PPA**, and call it `fileboxer`.
5. Install the tools:

   ```sh
   sudo apt install devscripts dput dpkg-dev
   ```

**For each version**, in its tag. The name and address must be the ones of the key:

```sh
export DEBFULLNAME="..." DEBEMAIL="..."
packaging/launchpad/build.sh resolute 26.04
packaging/launchpad/build.sh noble 24.04

for file in artifacts/launchpad/*_source.changes; do
  debsign "$file"
  dput ppa:<user>/fileboxer "$file"
done
```

Launchpad sends a message when it accepts them, and the page of the PPA shows the builds. A version that was accepted cannot be uploaded again: to correct
only the packaging, add a revision, as in `packaging/launchpad/build.sh resolute 26.04 2`. Keep `artifacts/launchpad` until then, because all the
uploads of a version must have the same original files.

After that, anybody can install it:

```sh
sudo add-apt-repository ppa:<user>/fileboxer
sudo apt install fileboxer
```

To try the source package before uploading it, build it in a clean system without network. `sbuild` and `pbuilder` do that.

## Flathub

**Read this before starting.** The [requirements of Flathub](https://docs.flathub.org/docs/for-app-authors/requirements#generative-ai-policy) say that:

- The manifest must not have anything that was made with the help of AI, even if that is declared.
- AI tools must not open the pull request, or write its description, commits or replies.
- The parts of the application that were made with AI must be declared, saying which and how much. The reviewers can refuse the application because of it.
- Hiding it can lead to a permanent ban.

An AI wrote much of this repository, including the files of `packaging/flatpak`. **Do not copy them to Flathub.** They only make the bundle of the
GitHub releases, which does not depend on Flathub accepting anything.

If you want to submit it, write the manifest yourself:

1. Read the [requirements](https://docs.flathub.org/docs/for-app-authors/requirements), the
   [submission](https://docs.flathub.org/docs/for-app-authors/submission) and the
   [permissions](https://docs.flathub.org/docs/for-app-authors/requirements#permissions).
2. The manifest must build the source of a tag, without network. The
   [documentation of Flatpak](https://docs.flatpak.org/en/latest/) and the
   [generator for Cargo](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo) explain how, and other Rust applications in
   [Flathub](https://github.com/flathub) are examples.
3. Follow the steps of the submission page, and write the pull request and the declaration about AI in your own words.

Two other rules may be a problem. Flathub does not accept console software, so what is presented must be the desktop application. And it does not accept
translations made by machines, so a person should review the ones in `crates/fileboxer-desktop/src/texts`.

It can also be useful to ask in the [Matrix room of Flathub](https://matrix.to/#/#flathub:matrix.org) before doing the work.
