# Сборка Influence под Android (Rust + Kotlin)

## 1. Требования

1. Установленный Rust и цели компиляции под Android:
   ```bash
   rustup target add aarch64-linux-android armv7-linux-androideabi
   ```
2. Утилита `cargo-ndk`:
   ```bash
   cargo install cargo-ndk
   ```
3. **Android SDK + Android NDK** (рекомендуется NDK r26+ или r27) и **JDK 17** (можно установить через Android Studio → SDK Manager).
4. Переменные окружения:
   - `ANDROID_HOME` (путь к Android SDK)
   - `ANDROID_NDK_HOME` (путь к NDK, например `...\Android\Sdk\ndk\27.0.12077973`)
   - `JAVA_HOME` (путь к JDK 17)

## 2. Сборка `.so` библиотек и APK

На Windows (PowerShell):
```powershell
# Только скомпилировать Rust-библиотеки в android/app/src/main/jniLibs/
./scripts/build-android.ps1

# Скомпилировать Rust + собрать APK через Gradle (если установлен gradle/gradlew)
./scripts/build-android.ps1 -AssembleApk
```

На Linux / macOS:
```bash
./scripts/build-android.sh --apk
```

Также папку `android/` можно открыть напрямую в **Android Studio** (после запуска `build-android.ps1` / `build-android.sh` для генерации `.so` файлов в `jniLibs`) и нажать **Run**.

## 3. Примечания по устройству Android-интеграции

- Крейт `crates/influence-android` собирается как `cdylib` (`libinfluence_android.so`).
- Kotlin-активность `com.influence.game.MainActivity` загружает библиотеку и передаёт события поверхности OpenGL ES и мультитача в `quad_native.QuadNative`.
- Реализация ввода в `influence-app/src/input.rs` поддерживает мультитач-зум двумя пальцами (pinch), перетаскивание карты одним пальцем, короткий тап и долгое нажатие (`0.45s`) для максимального апгрейда.
