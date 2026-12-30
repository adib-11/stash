#!/usr/bin/env bash
# Build the self-contained llama.cpp tools that installers bundle beside the app.
set -euo pipefail
cd "$(dirname "$0")/../src-tauri"
triple=$(rustc -vV | sed -n 's/^host: //p')
tag=b12359
commit=b1b770d90d94cad9e9ea5b993bdbc383a522fb28
src=${RUNNER_TEMP:-/tmp}/llama.cpp
rm -rf "$src" engine
git clone -q --depth 1 --branch "$tag" https://github.com/ggml-org/llama.cpp "$src"
[[ "$(git -C "$src" rev-parse HEAD)" == "$commit" ]]

flags=(-DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF
  -DLLAMA_OPENSSL=OFF -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_SERVER=OFF -DLLAMA_BUILD_APP=OFF)
ext=
case "$triple" in
  *windows*)
    ext=.exe
    # Static C runtime, so people do not need the Visual C++ redistributable.
    flags+=(-DCMAKE_POLICY_DEFAULT_CMP0091=NEW -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded) ;;
  *darwin*)
    flags+=(-DCMAKE_OSX_DEPLOYMENT_TARGET=13.3)
    if [[ $triple == x86_64* ]]; then flags+=(-DGGML_METAL=OFF); fi ;;
  *linux*)
    flags+=("-DCMAKE_EXE_LINKER_FLAGS=-static-libstdc++ -static-libgcc") ;;
  *) echo "Unsupported platform: $triple" >&2; exit 1 ;;
esac
cmake -S "$src" -B "$src/build" "${flags[@]}"
cmake --build "$src/build" --config Release --parallel 4 --target llama-embedding llama-completion

mkdir engine
cp "$src/LICENSE" engine/llama.cpp-LICENSE.txt
for tool in embedding completion; do
  built=$(find "$src/build/bin" -type f -name "llama-$tool$ext" | head -1)
  cp "$built" "engine/stash-llama-$tool-$triple$ext"
done
ls -l engine
