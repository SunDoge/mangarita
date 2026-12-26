import { binary } from "anvix/cargo";
import { genRule } from "anvix/core";
import { http } from "anvix/http";
import { native } from "anvix/native";
import { archive, macBundle } from "anvix/package";
import { host, target } from "anvix/platform";
import { readToml } from "anvix/toml";

const app = binary({
  name: "mangarita",
  package: "mangarita",
  bin: "mangarita",
  locked: true,
  env: target.os === "macos" ? { MACOSX_DEPLOYMENT_TARGET: "14.0" } : {},
});
const windows = target.triple === "x86_64-pc-windows-gnu";
if (windows || target.triple === "aarch64-apple-darwin") {
  const manifest = readToml("Cargo.toml") as { workspace: { package: { version: string } } };
  const version = manifest.workspace.package.version;
  const ort = "1.32.0";
  const prefix = `onnxruntime-${windows ? "win-x64" : "osx-arm64"}-${ort}`;
  const url = `https://github.com/microsoft/onnxruntime/releases/download/v${ort}/${prefix}` as const;
  const sdk = native.prebuilt({
    name: "onnxruntime",
    version: ort,
    sources: {
      [target.triple]: {
        urls: [`${url}.${windows ? "zip" : "tgz"}`],
        sha256: windows
          ? "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127"
          : "8ddca23f532b9d4fbb279ba9b08dab6c0ac94fdc9aec2eb44a1db7049216c043",
        format: windows ? "zip" : "tar.gz",
      },
    },
    stripPrefix: prefix,
  });
  const resources = windows ? "" : "Resources/";
  const common = {
    [resources + "LICENSE"]: "LICENSE",
    [resources + "NOTICE"]: "NOTICE",
    [resources + "README.txt"]: windows ? "packaging/windows/README.txt" : "packaging/macos/README.txt",
    [resources + "models/ONNXRuntime-LICENSE.txt"]: sdk.file({ name: "ort-license", path: "LICENSE" }),
    [resources + "models/ONNXRuntime-ThirdPartyNotices.txt"]: sdk.file({
      name: "ort-notices",
      path: "ThirdPartyNotices.txt",
    }),
  };
  if (windows) {
    const folder = `Mangarita-${version}-windows-x64-portable`;
    archive({
      name: "release",
      format: "zip",
      out: folder + ".zip",
      prefix: folder,
      files: {
        ...common,
        "mangarita.exe": app,
        "portable.flag": "packaging/windows/portable.flag",
        "models/onnxruntime.dll": sdk.file({ name: "ort-lib", path: "lib/onnxruntime.dll" }),
        "models/onnxruntime_providers_shared.dll": sdk.file({
          name: "ort-provider",
          path: "lib/onnxruntime_providers_shared.dll",
        }),
      },
    });
  } else {
    const bundle = macBundle({
      name: "bundle",
      product: "Mangarita",
      identifier: "dev.mangarita.Mangarita",
      executable: "mangarita",
      version,
      files: {
        ...common,
        "MacOS/mangarita": app,
        "Frameworks/libonnxruntime.dylib": sdk.file({
          name: "ort-lib",
          path: `lib/libonnxruntime.${ort}.dylib`,
        }),
      },
    });
    const signer = host.os === "linux" && host.arch === "x86_64"
      ? [http.file({
        name: "apple-codesign",
        out: "apple-codesign.tar.gz",
        urls: [
          "https://github.com/indygreg/apple-platform-rs/releases/download/apple-codesign/0.29.0/apple-codesign-0.29.0-x86_64-unknown-linux-musl.tar.gz",
        ],
        sha256: "dbe85cedd8ee4217b64e9a0e4c2aef92ab8bcaaa41f20bde99781ff02e600002",
      })]
      : [];
    genRule({
      name: "release",
      package: true,
      out: `Mangarita-${version}-macos-arm64.zip`,
      tool: "python3",
      srcs: ["packaging/macos/sign.py"],
      args: ["{src:0}", bundle, "{out}", ...signer],
    });
  }
}
