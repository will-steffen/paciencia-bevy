# Paciência em Rust e Bevy

O Windows e o Android compilam o mesmo jogo em `src/`. O manifesto desktop usa `Cargo.toml` e o Android usa `android/Cargo.toml`. Mantenha os dois arquivos `Cargo.lock`, as fontes em `assets/` e seus arquivos de licença junto com o código.

## Primeiro uso em outro PC

1. Use Windows 10 ou 11 x64, com `curl.exe` e `tar.exe`. Instale o [Rustup](https://rustup.rs/) e os [Build Tools do Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) com **Desenvolvimento para desktop com C++**, MSVC x64 e Windows SDK. Reabra o terminal.
2. Copie o projeto inteiro ou extraia o ZIP em uma pasta gravável, de preferência curta. Ignore as pastas `target`. Para executar scripts, use PowerShell 7 ou Windows PowerShell 5.1.
3. Execute **Compilar-Android.cmd**. Na primeira vez, deixe a internet conectada. O script baixa cerca de 1,2 GB de ferramentas, além das dependências do Cargo. Reserve vários GB de espaço para a compilação. O APK de teste fica em `android/target/Paciencia-Bevy.apk`.
4. Para jogar no celular, conecte um Android ARM64 com Android 9 ou superior e Vulkan. Ative a depuração USB, desbloqueie o aparelho e autorize seu computador. Execute **Instalar-USB.cmd**. Ele usa o ADB do próprio ambiente, mesmo sem o ADB no PATH.

Para recompilar e abrir no aparelho em uma etapa, execute **Compilar-e-instalar.cmd**. Para baixar só as ferramentas, use **Preparar-Android.cmd**. No Windows, execute `cargo run --locked` para jogar ou `cargo test --locked` para rodar os testes a partir da raiz.

## Teste de desempenho no Android

Na raiz do projeto, execute `.\android\android.ps1 -Release -Instalar` no PowerShell para compilar com as otimizações do Cargo e abrir o jogo no aparelho. Para gerar o APK sem instalar, omita `-Instalar`. O arquivo fica em `android/target/Paciencia-Bevy-release.apk`. Para reinstalar esse arquivo sem recompilar, use `.\android\android.ps1 -Release -SomenteInstalar`.

As duas versões usam a mesma chave de teste e o mesmo identificador. A instalação substitui a versão anterior no aparelho. Os atalhos de desenvolvimento continuam gerando e instalando o APK Dev.

## Configuração e assinatura

O script usa Rust estável MSVC x64 (testado com 1.100.1), Bevy 0.20.1, alvo `aarch64-linux-android`, JDK 17.0.21.1, NDK r29, API 35 rev. 2, Build Tools 35.0.0 e Platform Tools 37.0.3. A compilação Android usa NativeActivity, API mínima 28 e bibliotecas ARM64. O script confere o SHA-256 dos pacotes baixados e verifica a assinatura e o alinhamento do APK.

Por padrão, as ferramentas ficam em `%USERPROFILE%\Documents\Codex\Android`. Para usar outra pasta, defina `PACIENCIA_ANDROID_HOME` antes de executar os comandos. Escolha uma pasta vazia dedicada. O instalador usa a estrutura de pastas do projeto. Caso um download seja interrompido, execute novamente.

O script usa `chaves/debug.jks` na raiz do projeto. A pasta `chaves/` fica fora do Git e do ZIP de código. Guarde uma cópia privada dessa pasta. Para atualizar o app já instalado, restaure a pasta no novo PC antes de compilar. Se a chave local estiver ausente, o script copia a antiga da pasta de ferramentas, quando disponível. Se nenhuma existir, gera uma nova chave de teste. Não use essa chave em produção.

## Diagnóstico

- **Mais de um aparelho** — use `./android/android.ps1 -Instalar -Serial NUMERO` no PowerShell. O instalador usa a porta 5042. Confira os aparelhos com `& "$HOME\Documents\Codex\Android\platform-tools\adb.exe" -P 5042 devices -l`.
- **Dispositivo ausente** — confira o cabo de dados, a autorização e o driver USB do fabricante.
- **Assinatura incompatível** — restaure a chave do computador em que foi gerado o APK instalado.
- **Alterar nome, pacote ou ícone** — edite `android/AndroidManifest.xml` e `android/res/drawable/icon.xml`. Se mudar o pacote, atualize também a chamada de abertura no final de `android/android.ps1`.
- **Atualizar dependências** — revise as versões nos dois manifestos Cargo e regenere os dois arquivos de bloqueio. O código de toque está em `src/board/input.rs` e as margens do Android em `src/board.rs`.
