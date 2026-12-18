# Plano de desenvolvimento do Paciência

O objetivo é criar um Paciência Klondike para desktop em Rust e Bevy, com interface em português e uma partida jogável da distribuição até a vitória. O projeto já abre uma janela com `cargo run` no Windows usando a toolchain MSVC. A implementação do jogo começa na etapa 1.

Trabalharemos uma etapa por vez. Ao concluir uma etapa, vamos conferir seu critério de conclusão, marcar a caixa correspondente e revisar o resultado antes de começar a próxima.

## Regras da primeira versão

- Usar um baralho de 52 cartas e distribuir 28 em sete colunas, com uma a sete cartas por coluna. Começar com a última carta de cada coluna virada para cima.
- Virar uma carta por vez do monte de compra para o descarte. Quando o monte acabar, permitir que o descarte volte ao monte na ordem original, sem embaralhar.
- Montar sequências decrescentes de cores alternadas nas colunas. Permitir mover uma carta descoberta ou uma sequência válida. Colunas vazias só recebem reis ou sequências que começam com um rei.
- Construir as quatro fundações por naipe, do ás ao rei. Permitir devolver a carta do topo de uma fundação às colunas quando a jogada for válida.
- Revelar a próxima carta de uma coluna quando ela ficar exposta. Encerrar a partida com vitória quando todas as 52 cartas estiverem nas fundações.

## Etapas

### 1. Modelar o baralho e distribuir a partida

- [x] Representar cartas, naipes, valores, colunas, monte de compra, descarte e fundações em Rust.
- Implementar o embaralhamento e a distribuição inicial. Permitir reproduzir uma distribuição nos testes.
- **Concluída quando** os testes confirmarem 52 cartas únicas, 28 cartas nas colunas, 24 no monte, sete cartas visíveis e descarte e fundações vazios.

### 2. Implementar as regras e a vitória

- [x] Implementar compra, reciclagem do monte, validação de movimentos, revelação de cartas e detecção de vitória no modelo da partida.
- Fazer jogadas inválidas deixarem o estado intacto. Cobrir as regras com testes que não precisem abrir uma janela.
- **Concluída quando** os testes cobrirem movimentos válidos e inválidos, reciclagem na ordem correta, conservação das 52 cartas e vitória.

### 3. Desenhar o tabuleiro no Bevy

- [x] Exibir as sete colunas, o monte de compra, o descarte e as quatro fundações a partir do estado da partida.
- Criar um visual próprio para as cartas, com valores e naipes legíveis, verso distinto e espaços vazios identificáveis. Ajustar o tabuleiro ao redimensionamento da janela.
- **Concluída quando** `cargo run` mostrar uma distribuição legível e as pilhas permanecerem acessíveis com a janela redimensionada.

### 4. Tornar a partida jogável com o mouse

- [x] Conectar compra, reciclagem e movimentos às regras implementadas na etapa 2.
- Permitir selecionar uma carta ou sequência e clicar no destino, além de arrastar e soltar. Dar retorno visual sobre a seleção e cancelar solturas inválidas.
- **Concluída quando** for possível jogar pelo tabuleiro e confirmar que a interface acompanha cada alteração no estado da partida.

### 5. Adicionar controles e feedback da partida

- [x] Adicionar nova partida, desfazer, contador de jogadas e tela de vitória com opção de jogar novamente.
- Fazer o desfazer restaurar uma jogada inteira, incluindo cartas reveladas e alterações no monte ou no descarte. Reiniciar o histórico e o contador ao abrir uma nova partida.
- **Concluída quando** for possível desfazer compra, reciclagem e movimentos, reiniciar a partida e acionar a tela de vitória a partir de um estado de teste.

### 6. Validar e documentar a primeira versão

- [ ] Passar por uma partida completa com uma distribuição conhecida e conferir os casos de descarte vazio, coluna vazia, jogada inválida, desistência e vitória.
- Executar `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test` e `cargo run`. Corrigir os problemas encontrados.
- Documentar no README como executar o jogo no Windows, quais são os controles e quais regras a primeira versão usa.
- **Concluída quando** os testes passarem e uma nova pessoa conseguir iniciar e jogar seguindo o README.

## Preparação para celular

- [x] Adaptar o tabuleiro a telas verticais, mantendo as sete colunas visíveis e alinhando as áreas de interação às cartas.
- [ ] Adaptar os controles para toque e validar a partida em aparelho antes da publicação.
