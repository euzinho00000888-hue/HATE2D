# HATE2D

Framework 2D em Rust inspirado no [LÖVE](https://love2d.org/), com IDE embutida para Android e PC.
Os jogos são escritos em Lua; `hate` é a tabela principal (`love` funciona como apelido).

## Usar
- **IDE no PC:** `hate2d [pasta]` abre no navegador (sem pasta, usa `~/hate2d_projeto`).
- **Rodar um jogo:** `hate2d jogo.hate` (ou `.love`).
- **Empacotar:** `hate2d --pack pasta jogo.hate`.
- **Jogo em um arquivo só:** `cat hate2d jogo.hate > meujogo` (no Windows: `copy /b hate2d.exe+jogo.hate meujogo.exe`).
- **Android:** instale o APK. O botão **Importar** aceita `.hate`, `.love`, `.zip`, imagens, `.ttf`, sons e `.lua`.
- **Do código:** `cargo run --release` (precisa de um compilador C).

`.hate` é o arquivo de jogo do HATE2D: um zip com `main.lua` na raiz (mesmo formato do `.love`).
A documentação com exemplos está em `site/docs.html`.

## HateLua
O Lua do HATE2D é o Lua 5.4 modificado (em `lua/`):
- `a += 1`, `-=`, `*=`, `/=`, `//=`, `%=`, `..=`
- `!=` além de `~=`
- `continue` (como último comando de um bloco)
- parecido com o LuaJIT que o LÖVE usa: `tostring(10/2)` dá `5`, `%d` aceita fração, `unpack`, `bit`, `math.pow`

## O que tem
Imagens PNG e JPG, quads, canvas, sprite batch, mesh, stencil, recorte, modos de mistura, shaders de pixel, partículas,
texto com fontes TTF, física (Box2D), threads e canais, áudio (WAV/OGG/MP3 e `SoundData`), teclado, mouse, toque,
controle, sensores, arquivos de save, `ImageData`, `love.math`, `love.data`, além de extras: `hate.collision`,
`hate.timer.after/every/tween`, `hate.filesystem.saveTable` e `hate.audio.beep`.

## Ainda não é um LÖVE completo
Há shaders de vértice e pixel (GPU), vídeo MP4/WebM, fontes de imagem, áudio 3D e efeitos. Não há shaders de computação nem texturas 3D/cubo, e várias funções faltam.
Jogos `.love` prontos podem não rodar. Veja a contagem função por função em [COMPATIBILIDADE.md](COMPATIBILIDADE.md).
Na IDE/APK o desenho usa WebGL2; sem WebGL cai para CPU (lenta).

## Publicar
1. Envie esta pasta para um repositório **público** chamado `HATE2D`, na branch `main`.
2. O workflow `build` gera APK, Windows e Linux e cria um Release.
3. Na Vercel, importe o mesmo repositório (o `vercel.json` já aponta para `site/`).

O APK é assinado com chave de depuração, que muda a cada build: para atualizar, desinstale o antigo
(isso apaga os projetos salvos no app, então copie seu código antes).

## Créditos
API inspirada no LÖVE (© LOVE Development Team, licença zlib); o código do HATE2D foi escrito do zero.
Inclui [Lua 5.4](https://www.lua.org/) modificado (MIT), [Box2D](https://box2d.org/) (MIT) e a fonte
[DejaVu Sans](https://dejavu-fonts.github.io/). Licenças em `LICENSE` e `fonts/`.
