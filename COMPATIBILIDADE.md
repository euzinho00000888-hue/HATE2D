# Compatibilidade com o LÖVE

Contagem das funções de módulo (`love.modulo.funcao`) do código-fonte do LÖVE (ramo de desenvolvimento 12.0),
checadas dentro do HATE2D: **274 de 387 (71%)**.

Atenção: isso mede se a função **existe**, não se ela se comporta igual ao LÖVE em tudo. Métodos de objetos
(`Image:`, `Body:` etc.) não entram na contagem. Funções que existem mas não fazem nada contam como faltando.

| Módulo | Funções |
|---|---|
| love.audio | 32 de 34 |
| love.data | 10 de 10 |
| love.event | 6 de 8 |
| love.filesystem | 27 de 42 |
| love.font | 0 de 5 |
| love.graphics | 78 de 130 |
| love.image | 1 de 4 |
| love.joystick | 4 de 8 |
| love.keyboard | 9 de 11 |
| love.math | 10 de 10 |
| love.mouse | 17 de 19 |
| love.physics | 26 de 31 |
| love.sensor | 5 de 5 |
| love.sound | 1 de 2 |
| love.system | 7 de 10 |
| love.thread | 3 de 3 |
| love.timer | 6 de 6 |
| love.touch | 2 de 5 |
| love.video | 1 de 1 |
| love.window | 29 de 43 |

## O que tem limite
- **Dois modos de desenho**: na IDE e no APK o desenho roda na GPU (WebGL2), com shaders de vértice e de pixel,
  `mat3`/`mat4`, profundidade, stencil e canvases com `depth24`. O modo por CPU (testes e sem WebGL) interpreta um
  subconjunto de GLSL e é lento. Na GPU, ler pixels de canvas (`newImageData`, `getPixel`) devolve vazio.
- **Threads e canais**: funcionam. Na thread principal, `demand`, `supply` e `wait` esperam no máximo 5 segundos.
- **Som**: Web Audio, com posição 3D, filtros e efeitos (reverb, echo, distortion, chorus, flanger, ringmodulator,
  compressor, equalizer). `SoundData` só lê WAV PCM de 8 ou 16 bits; não há gravação nem fila (`newQueueableSource`).
  Os efeitos usam Web Audio e não são idênticos ao OpenAL do LÖVE.
- **Vídeo**: `love.graphics.newVideo` com MP4 e WebM (o que o navegador/WebView toca; Ogg Theora não). Só no modo GPU.
- **Janela**: a tela cheia só entra depois de um toque ou tecla (regra do navegador); `showMessageBox` não espera a
  resposta; várias funções de janela existem só para o jogo não quebrar.
- **Física**: Box2D 3.x (o LÖVE usa o 2.4), então o comportamento pode variar. Sem `preSolve`/`postSolve`, juntas de
  engrenagem e polia.
- **Imagens e fontes**: PNG e JPG (sem CMYK); `newImageFont` funciona. Sem BMP, BMFont nem OTF com contornos CFF.
- **Não existe**: shaders de computação, texturas 3D/cubo/array.

## Funções que faltam
### love.audio
`getOutputSpatializationFilters`, `newQueueableSource`

### love.event
`pump`, `setModalDrawCallback`

### love.filesystem
`areSymlinksEnabled`, `canonicalizeRealPath`, `getAppdataDirectory`, `getFullCommonPath`, `getIdentity`, `getUserDirectory`, `getWorkingDirectory`, `init`, `isFused`, `mountCommonPath`, `mountFullPath`, `openNativeFile`, `setIdentity`, `unmountCommonPath`, `unmountFullPath`

### love.font
`newBMFontRasterizer`, `newGlyphData`, `newImageRasterizer`, `newRasterizer`, `newTrueTypeRasterizer`

### love.graphics
`copyBuffer`, `copyBufferToTexture`, `copyTextureToBuffer`, `dispatchIndirect`, `dispatchThreadgroups`, `drawFromShader`, `drawFromShaderIndirect`, `drawIndirect`, `drawInstanced`, `drawLayer`, `getBlendState`, `getDPIScale`, `getDefaultMipmapFilter`, `getFrontFaceWinding`, `getLineJoin`, `getLineStyle`, `getPixelDimensions`, `getPixelHeight`, `getPixelWidth`, `getQuadIndexBuffer`, `getRendererInfo`, `getStats`, `getStencilMode`, `getStencilState`, `getSupported`, `getSystemLimits`, `getTextureFormats`, `getTextureTypes`, `isActive`, `isCreated`, `isGammaCorrect`, `isLowPowerPreferred`, `newArrayImage`, `newArrayTexture`, `newBuffer`, `newComputeShader`, `newCubeImage`, `newCubeTexture`, `newTextureView`, `newVolumeImage`, `newVolumeTexture`, `present`, `readbackBuffer`, `readbackBufferAsync`, `readbackTexture`, `readbackTextureAsync`, `setBlendState`, `setLineJoin`, `setLineStyle`, `setProjection`, `setStencilMode`, `setStencilState`

### love.image
`isCompressed`, `newCompressedData`, `newCubeFaces`

### love.joystick
`getGamepadMappingString`, `loadGamepadMappings`, `saveGamepadMappings`, `setGamepadMapping`

### love.keyboard
`isModifierActive`, `isScreenKeyboardVisible`

### love.mouse
`getRelativeMode`, `isGrabbed`

### love.physics
`computeAngularFrequency`, `computeAngularStiffness`, `getDistance`, `newGearJoint`, `newPulleyJoint`

### love.sound
`newDecoder`

### love.system
`getPowerInfo`, `getPreferredLocales`, `hasBackgroundMusic`

### love.touch
`getDeviceType`, `getPressure`, `isMouse`

### love.window
`getDisplayCount`, `getDisplayName`, `getFullscreenModes`, `getPointer`, `getPosition`, `getSafeArea`, `getVSync`, `hasMouseFocus`, `isMaximized`, `isMinimized`, `isOccluded`, `setIcon`, `setVSync`, `showFileDialog`
