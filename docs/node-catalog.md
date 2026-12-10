**Historical Natron/G’MIC reference catalog — NOT an inventory of implemented Craft Compositor node kernels.** For current packages and boundaries see [architecture](current-architecture.md), and inspect `composition-core::NodeOp` and `composition-node-registry` for supported node operations.

> **R64 current note:** this is a historical Natron-oriented catalog, not the list of currently implemented `NodeOp` variants. The current 49-operation contract inventory is in [R61 channel tracking](progress/2026-12-09-r61-channel-tracking.md), and [packet channels](packet-channels.md) explains creation, modification, pass-through and dirty semantics.

# Каталог нод оригинального Natron

Источник: документация оригинального Natron 2.6 из предоставленного архива, 572 описания плагинов.

Каталог показывает, какие плагины описаны в комплекте исходников Natron. Наличие записи не означает, что этот модуль установлен, совместим или реализован в ComposeCraft.

На текущем этапе вычисляются только Read, Write, Background, Solid, Exposure, Invert, Grade, ColorCorrect, Merge, Over, Viewer, Output и ImageInput. Нереализованные элементы доступны для ознакомления в каталоге GUI, но не создаются как рабочие ноды.

| Семейство | Имя | ID плагина |
|---|---|---|
| CImg | Arc | `net.fxarena.openfx.Arc` |
| CImg | AudioCurve | `net.fxarena.openfx.AudioCurve` |
| CImg | Bloom | `net.sf.cimg.CImgBloom` |
| CImg | Blur | `net.sf.cimg.CImgBlur` |
| CImg | Charcoal | `net.fxarena.openfx.Charcoal` |
| CImg | ChromaBlur | `net.sf.cimg.CImgChromaBlur` |
| CImg | Dilate | `net.sf.cimg.CImgDilate` |
| CImg | Distance | `eu.cimg.Distance` |
| CImg | EdgeDetect | `eu.cimg.EdgeDetect` |
| CImg | EdgeExtend | `eu.cimg.EdgeExtend` |
| CImg | Edges | `net.fxarena.openfx.Edges` |
| CImg | Equalize | `net.sf.cimg.CImgEqualize` |
| CImg | Erode | `net.sf.cimg.CImgErode` |
| CImg | ErodeBlur | `eu.cimg.ErodeBlur` |
| CImg | ErodeSmooth | `net.sf.cimg.CImgErodeSmooth` |
| CImg | GMICExpr | `net.sf.cimg.CImgExpression` |
| CImg | HistEQ | `net.sf.cimg.CImgHistEQ` |
| CImg | Implode | `net.fxarena.openfx.Implode` |
| CImg | Inpaint | `eu.cimg.Inpaint` |
| CImg | Laplacian | `net.sf.cimg.CImgLaplacian` |
| CImg | Matrix3x3 | `eu.cimg.CImgMatrix3x3` |
| CImg | Matrix5x5 | `eu.cimg.CImgMatrix5x5` |
| CImg | Median | `net.sf.cimg.CImgMedian` |
| CImg | Modulate | `net.fxarena.openfx.Modulate` |
| CImg | Morphology | `net.fxarena.openfx.Morphology` |
| CImg | Noise | `net.sf.cimg.CImgNoise` |
| CImg | Oilpaint | `net.fxarena.openfx.Oilpaint` |
| CImg | Plasma | `net.sf.cimg.CImgPlasma` |
| CImg | Polar | `net.fxarena.openfx.Polar` |
| CImg | Polaroid | `net.fxarena.openfx.Polaroid` |
| CImg | ReadPSD | `net.fxarena.openfx.ReadPSD` |
| CImg | ReadSVG | `net.fxarena.openfx.ReadSVG` |
| CImg | Reflection | `net.fxarena.openfx.Reflection` |
| CImg | Roll | `net.fxarena.openfx.Roll` |
| CImg | Sharpen | `net.sf.cimg.CImgSharpen` |
| CImg | SharpenInvDiff | `net.sf.cimg.CImgSharpenInvDiff` |
| CImg | SharpenShock | `net.sf.cimg.CImgSharpenShock` |
| CImg | Sketch | `net.fxarena.openfx.Sketch` |
| CImg | SmoothAnisotropic | `net.sf.cimg.CImgSmooth` |
| CImg | SmoothBilateral | `net.sf.cimg.CImgBilateral` |
| CImg | SmoothBilateralGuided | `net.sf.cimg.CImgBilateralGuided` |
| CImg | SmoothGuided | `net.sf.cimg.CImgGuided` |
| CImg | SmoothPatchBased | `net.sf.cimg.CImgDenoise` |
| CImg | SmoothRollingGuidance | `net.sf.cimg.CImgRollingGuidance` |
| CImg | Soften | `net.sf.cimg.CImgSoften` |
| CImg | Swirl | `net.fxarena.openfx.Swirl` |
| CImg | Text | `net.fxarena.openfx.Text` |
| CImg | Texture | `net.fxarena.openfx.Texture` |
| CImg | Tile | `net.fxarena.openfx.Tile` |
| CImg | Wave | `net.fxarena.openfx.Wave` |
| G'MIC | About G’MIC | `eu.gmic.AboutGMIC` |
| G'MIC | G’MIC 3D Blocks | `eu.gmic.3DBlocks` |
| G'MIC | G’MIC 3D Colored Object | `eu.gmic.3DColoredObject` |
| G'MIC | G’MIC 3D Elevation | `eu.gmic.3DElevation` |
| G'MIC | G’MIC 3D Extrusion | `eu.gmic.3DExtrusion` |
| G'MIC | G’MIC 3D Image Object | `eu.gmic.3DImageObject` |
| G'MIC | G’MIC 3D Lathing | `eu.gmic.3DLathing` |
| G'MIC | G’MIC 3D Random Objects | `eu.gmic.3DRandomObjects` |
| G'MIC | G’MIC Abstraction | `eu.gmic.Abstraction` |
| G'MIC | G’MIC Add Grain | `eu.gmic.AddGrain` |
| G'MIC | G’MIC Align Layers | `eu.gmic.AlignLayers` |
| G'MIC | G’MIC Apply External CLUT | `eu.gmic.ApplyExternalCLUT` |
| G'MIC | G’MIC Array Faded | `eu.gmic.ArrayFaded` |
| G'MIC | G’MIC Array Mirrored | `eu.gmic.ArrayMirrored` |
| G'MIC | G’MIC Array Random | `eu.gmic.ArrayRandom` |
| G'MIC | G’MIC Array Random Colors | `eu.gmic.ArrayRandomColors` |
| G'MIC | G’MIC Array Regular | `eu.gmic.ArrayRegular` |
| G'MIC | G’MIC Ascii Art | `eu.gmic.AsciiArt` |
| G'MIC | G’MIC B&W Stencil | `eu.gmic.BWStencil` |
| G'MIC | G’MIC Ball | `eu.gmic.Ball` |
| G'MIC | G’MIC Bandpass | `eu.gmic.Bandpass` |
| G'MIC | G’MIC Barnsley Fern | `eu.gmic.BarnsleyFern` |
| G'MIC | G’MIC Basic Adjustments | `eu.gmic.BasicAdjustments` |
| G'MIC | G’MIC Bayer Filter | `eu.gmic.BayerFilter` |
| G'MIC | G’MIC Bayer Reconstruction | `eu.gmic.BayerReconstruction` |
| G'MIC | G’MIC Black & White | `eu.gmic.BlackWhite` |
| G'MIC | G’MIC Blend Average All | `eu.gmic.BlendAverageAll` |
| G'MIC | G’MIC Blend Edges | `eu.gmic.BlendEdges` |
| G'MIC | G’MIC Blend Fade | `eu.gmic.BlendFade` |
| G'MIC | G’MIC Blend Median | `eu.gmic.BlendMedian` |
| G'MIC | G’MIC Blend Seamless | `eu.gmic.BlendSeamless` |
| G'MIC | G’MIC Blend Standard | `eu.gmic.BlendStandard` |
| G'MIC | G’MIC Blur Angular | `eu.gmic.BlurAngular` |
| G'MIC | G’MIC Blur Bloom | `eu.gmic.BlurBloom` |
| G'MIC | G’MIC Blur Depth-of-Field | `eu.gmic.BlurDepthofField` |
| G'MIC | G’MIC Blur Gaussian | `eu.gmic.BlurGaussian` |
| G'MIC | G’MIC Blur Glow | `eu.gmic.BlurGlow` |
| G'MIC | G’MIC Blur Linear | `eu.gmic.BlurLinear` |
| G'MIC | G’MIC Blur Radial | `eu.gmic.BlurRadial` |
| G'MIC | G’MIC Bokeh | `eu.gmic.Bokeh` |
| G'MIC | G’MIC Boost Chromaticity | `eu.gmic.BoostChromaticity` |
| G'MIC | G’MIC Boost-Fade | `eu.gmic.BoostFade` |
| G'MIC | G’MIC Box Fitting | `eu.gmic.BoxFitting` |
| G'MIC | G’MIC Brushify | `eu.gmic.Brushify` |
| G'MIC | G’MIC Burn | `eu.gmic.Burn` |
| G'MIC | G’MIC Camouflage | `eu.gmic.Camouflage` |
| G'MIC | G’MIC Canvas | `eu.gmic.Canvas` |
| G'MIC | G’MIC Canvas Texture | `eu.gmic.CanvasTexture` |
| G'MIC | G’MIC Cartesian Transform | `eu.gmic.CartesianTransform` |
| G'MIC | G’MIC Cartoon | `eu.gmic.Cartoon` |
| G'MIC | G’MIC Channel Processing | `eu.gmic.ChannelProcessing` |
| G'MIC | G’MIC Channels to Layers | `eu.gmic.ChannelstoLayers` |
| G'MIC | G’MIC Charcoal | `eu.gmic.Charcoal` |
| G'MIC | G’MIC Chessboard | `eu.gmic.Chessboard` |
| G'MIC | G’MIC Chromatic Aberrations | `eu.gmic.ChromaticAberrations` |
| G'MIC | G’MIC Circle Abstraction | `eu.gmic.CircleAbstraction` |
| G'MIC | G’MIC Circle Art | `eu.gmic.CircleArt` |
| G'MIC | G’MIC Circle Transform | `eu.gmic.CircleTransform` |
| G'MIC | G’MIC CLUT from After Before Layers | `eu.gmic.CLUTfromAfterBeforeLayers` |
| G'MIC | G’MIC Color Balance | `eu.gmic.ColorBalance` |
| G'MIC | G’MIC Color Blindness | `eu.gmic.ColorBlindness` |
| G'MIC | G’MIC Color Presets | `eu.gmic.ColorPresets` |
| G'MIC | G’MIC Colorful Blobs | `eu.gmic.ColorfulBlobs` |
| G'MIC | G’MIC Colorize Lineart Auto-Fill | `eu.gmic.ColorizeLineartAutoFill` |
| G'MIC | G’MIC Colorize Lineart Propagation | `eu.gmic.ColorizeLineartPropagation` |
| G'MIC | G’MIC Colorize Lineart Smart Coloring | `eu.gmic.ColorizeLineartSmartColoring` |
| G'MIC | G’MIC Colorize Photographs | `eu.gmic.ColorizePhotographs` |
| G'MIC | G’MIC Colorize with Colormap | `eu.gmic.ColorizewithColormap` |
| G'MIC | G’MIC Colormap | `eu.gmic.Colormap` |
| G'MIC | G’MIC Colors to Layers | `eu.gmic.ColorstoLayers` |
| G'MIC | G’MIC Conformal Maps | `eu.gmic.ConformalMaps` |
| G'MIC | G’MIC Contrast Swiss Mask | `eu.gmic.ContrastSwissMask` |
| G'MIC | G’MIC Convolve | `eu.gmic.Convolve` |
| G'MIC | G’MIC Cracks | `eu.gmic.Cracks` |
| G'MIC | G’MIC Crease | `eu.gmic.Crease` |
| G'MIC | G’MIC Crystal | `eu.gmic.Crystal` |
| G'MIC | G’MIC Crystal Background | `eu.gmic.CrystalBackground` |
| G'MIC | G’MIC Cubism | `eu.gmic.Cubism` |
| G'MIC | G’MIC Cupid | `eu.gmic.Cupid` |
| G'MIC | G’MIC Curvature | `eu.gmic.Curvature` |
| G'MIC | G’MIC Custom Code Global | `eu.gmic.CustomCodeGlobal` |
| G'MIC | G’MIC Custom Code Local | `eu.gmic.CustomCodeLocal` |
| G'MIC | G’MIC Customize CLUT | `eu.gmic.CustomizeCLUT` |
| G'MIC | G’MIC Cutout | `eu.gmic.Cutout` |
| G'MIC | G’MIC Decompose Channels | `eu.gmic.DecomposeChannels` |
| G'MIC | G’MIC Deinterlace | `eu.gmic.Deinterlace` |
| G'MIC | G’MIC Details Equalizer | `eu.gmic.DetailsEqualizer` |
| G'MIC | G’MIC Detect Skin | `eu.gmic.DetectSkin` |
| G'MIC | G’MIC Dices | `eu.gmic.Dices` |
| G'MIC | G’MIC Difference of Gaussians | `eu.gmic.DifferenceofGaussians` |
| G'MIC | G’MIC Diffusion Tensors | `eu.gmic.DiffusionTensors` |
| G'MIC | G’MIC Dirty | `eu.gmic.Dirty` |
| G'MIC | G’MIC Distance Transform | `eu.gmic.DistanceTransform` |
| G'MIC | G’MIC Distort Lens | `eu.gmic.DistortLens` |
| G'MIC | G’MIC Dithering | `eu.gmic.Dithering` |
| G'MIC | G’MIC Dragon Curve | `eu.gmic.DragonCurve` |
| G'MIC | G’MIC Drawn Montage | `eu.gmic.DrawnMontage` |
| G'MIC | G’MIC Drop Shadow | `eu.gmic.DropShadow` |
| G'MIC | G’MIC Drop Shadow 3D | `eu.gmic.DropShadow3D` |
| G'MIC | G’MIC Drop Water | `eu.gmic.DropWater` |
| G'MIC | G’MIC Droste | `eu.gmic.Droste` |
| G'MIC | G’MIC Edges | `eu.gmic.Edges` |
| G'MIC | G’MIC Edges Offsets | `eu.gmic.EdgesOffsets` |
| G'MIC | G’MIC Ellipsionism | `eu.gmic.Ellipsionism` |
| G'MIC | G’MIC Engrave | `eu.gmic.Engrave` |
| G'MIC | G’MIC Equalize HSI-HSL-HSV | `eu.gmic.EqualizeHSIHSLHSV` |
| G'MIC | G’MIC Equalize HSV | `eu.gmic.EqualizeHSV` |
| G'MIC | G’MIC Equalize Local Histograms | `eu.gmic.EqualizeLocalHistograms` |
| G'MIC | G’MIC Equalize Shadow | `eu.gmic.EqualizeShadow` |
| G'MIC | G’MIC Equation Plot Parametric | `eu.gmic.EquationPlotParametric` |
| G'MIC | G’MIC Equation Plot Y=f(X) | `eu.gmic.EquationPlotYfX` |
| G'MIC | G’MIC Equirectangular to Nadir-Zenith | `eu.gmic.EquirectangulartoNadirZenith` |
| G'MIC | G’MIC Euclidean Polar | `eu.gmic.EuclideanPolar` |
| G'MIC | G’MIC Extract Objects | `eu.gmic.ExtractObjects` |
| G'MIC | G’MIC Fade Layers | `eu.gmic.FadeLayers` |
| G'MIC | G’MIC Felt Pen | `eu.gmic.FeltPen` |
| G'MIC | G’MIC Fish-Eye | `eu.gmic.FishEye` |
| G'MIC | G’MIC Flip & Rotate Blocs | `eu.gmic.FlipRotateBlocs` |
| G'MIC | G’MIC Flower | `eu.gmic.Flower` |
| G'MIC | G’MIC Fourier Analysis | `eu.gmic.FourierAnalysis` |
| G'MIC | G’MIC Fourier Transform | `eu.gmic.FourierTransform` |
| G'MIC | G’MIC Fourier Watermark | `eu.gmic.FourierWatermark` |
| G'MIC | G’MIC Fractalize | `eu.gmic.Fractalize` |
| G'MIC | G’MIC Frame Blur | `eu.gmic.FrameBlur` |
| G'MIC | G’MIC Frame Cube | `eu.gmic.FrameCube` |
| G'MIC | G’MIC Frame Fuzzy | `eu.gmic.FrameFuzzy` |
| G'MIC | G’MIC Frame Mirror | `eu.gmic.FrameMirror` |
| G'MIC | G’MIC Frame Painting | `eu.gmic.FramePainting` |
| G'MIC | G’MIC Frame Pattern | `eu.gmic.FramePattern` |
| G'MIC | G’MIC Frame Regular | `eu.gmic.FrameRegular` |
| G'MIC | G’MIC Frame Round | `eu.gmic.FrameRound` |
| G'MIC | G’MIC Frame Smooth | `eu.gmic.FrameSmooth` |
| G'MIC | G’MIC Freaky B&W | `eu.gmic.FreakyBW` |
| G'MIC | G’MIC Freaky Details | `eu.gmic.FreakyDetails` |
| G'MIC | G’MIC Games & Demos | `eu.gmic.GamesDemos` |
| G'MIC | G’MIC Gear | `eu.gmic.Gear` |
| G'MIC | G’MIC Gradient Corners | `eu.gmic.GradientCorners` |
| G'MIC | G’MIC Gradient Custom Shape | `eu.gmic.GradientCustomShape` |
| G'MIC | G’MIC Gradient from Line | `eu.gmic.GradientfromLine` |
| G'MIC | G’MIC Gradient Linear | `eu.gmic.GradientLinear` |
| G'MIC | G’MIC Gradient Norm | `eu.gmic.GradientNorm` |
| G'MIC | G’MIC Gradient Radial | `eu.gmic.GradientRadial` |
| G'MIC | G’MIC Gradient Random | `eu.gmic.GradientRandom` |
| G'MIC | G’MIC Gradient RGB | `eu.gmic.GradientRGB` |
| G'MIC | G’MIC Grid Cartesian | `eu.gmic.GridCartesian` |
| G'MIC | G’MIC Grid Hexagonal | `eu.gmic.GridHexagonal` |
| G'MIC | G’MIC Grid Triangular | `eu.gmic.GridTriangular` |
| G'MIC | G’MIC Halftone | `eu.gmic.Halftone` |
| G'MIC | G’MIC Hard Sketch | `eu.gmic.HardSketch` |
| G'MIC | G’MIC Heart | `eu.gmic.Heart` |
| G'MIC | G’MIC Hearts | `eu.gmic.Hearts` |
| G'MIC | G’MIC Highlight Bloom | `eu.gmic.HighlightBloom` |
| G'MIC | G’MIC Histogram Analysis | `eu.gmic.HistogramAnalysis` |
| G'MIC | G’MIC Hope Poster | `eu.gmic.HopePoster` |
| G'MIC | G’MIC Hough Sketch | `eu.gmic.HoughSketch` |
| G'MIC | G’MIC Illuminate 2D Shape | `eu.gmic.Illuminate2DShape` |
| G'MIC | G’MIC Import Data | `eu.gmic.ImportData` |
| G'MIC | G’MIC Ink Wash | `eu.gmic.InkWash` |
| G'MIC | G’MIC Inpaint Holes | `eu.gmic.InpaintHoles` |
| G'MIC | G’MIC Inpaint Morphological | `eu.gmic.InpaintMorphological` |
| G'MIC | G’MIC Inpaint Multi-Scale | `eu.gmic.InpaintMultiScale` |
| G'MIC | G’MIC Inpaint Patch-Based | `eu.gmic.InpaintPatchBased` |
| G'MIC | G’MIC Inpaint Transport-Diffusion | `eu.gmic.InpaintTransportDiffusion` |
| G'MIC | G’MIC Intarsia | `eu.gmic.Intarsia` |
| G'MIC | G’MIC Isophotes | `eu.gmic.Isophotes` |
| G'MIC | G’MIC JPEG Artefacts | `eu.gmic.JPEGArtefacts` |
| G'MIC | G’MIC Kaleidoscope Blended | `eu.gmic.KaleidoscopeBlended` |
| G'MIC | G’MIC Kaleidoscope Polar | `eu.gmic.KaleidoscopePolar` |
| G'MIC | G’MIC Kaleidoscope Symmetry | `eu.gmic.KaleidoscopeSymmetry` |
| G'MIC | G’MIC Kuwahara | `eu.gmic.Kuwahara` |
| G'MIC | G’MIC Laplacian | `eu.gmic.Laplacian` |
| G'MIC | G’MIC Lava | `eu.gmic.Lava` |
| G'MIC | G’MIC Layers to Tiles | `eu.gmic.LayerstoTiles` |
| G'MIC | G’MIC Light Glow | `eu.gmic.LightGlow` |
| G'MIC | G’MIC Light Leaks | `eu.gmic.LightLeaks` |
| G'MIC | G’MIC Light Patch | `eu.gmic.LightPatch` |
| G'MIC | G’MIC Light Rays | `eu.gmic.LightRays` |
| G'MIC | G’MIC Lightning | `eu.gmic.Lightning` |
| G'MIC | G’MIC Linify | `eu.gmic.Linify` |
| G'MIC | G’MIC Lissajous | `eu.gmic.Lissajous` |
| G'MIC | G’MIC Local Normalization | `eu.gmic.LocalNormalization` |
| G'MIC | G’MIC Local Orientation | `eu.gmic.LocalOrientation` |
| G'MIC | G’MIC Local Processing | `eu.gmic.LocalProcessing` |
| G'MIC | G’MIC Lomo | `eu.gmic.Lomo` |
| G'MIC | G’MIC Lylejk’s Painting | `eu.gmic.LylejksPainting` |
| G'MIC | G’MIC Magic Details | `eu.gmic.MagicDetails` |
| G'MIC | G’MIC Make Seamless Diffusion | `eu.gmic.MakeSeamlessDiffusion` |
| G'MIC | G’MIC Make Seamless Patch-Based | `eu.gmic.MakeSeamlessPatchBased` |
| G'MIC | G’MIC Mandelbrot Julia Sets | `eu.gmic.MandelbrotJuliaSets` |
| G'MIC | G’MIC Marble | `eu.gmic.Marble` |
| G'MIC | G’MIC Maze | `eu.gmic.Maze` |
| G'MIC | G’MIC Mess with Bits | `eu.gmic.MesswithBits` |
| G'MIC | G’MIC Mighty Details | `eu.gmic.MightyDetails` |
| G'MIC | G’MIC Mineral Mosaic | `eu.gmic.MineralMosaic` |
| G'MIC | G’MIC Ministeck | `eu.gmic.Ministeck` |
| G'MIC | G’MIC Mixer CMYK | `eu.gmic.MixerCMYK` |
| G'MIC | G’MIC Mixer HSV | `eu.gmic.MixerHSV` |
| G'MIC | G’MIC Mixer Lab | `eu.gmic.MixerLab` |
| G'MIC | G’MIC Mixer PCA | `eu.gmic.MixerPCA` |
| G'MIC | G’MIC Mixer RGB | `eu.gmic.MixerRGB` |
| G'MIC | G’MIC Mixer YCbCr | `eu.gmic.MixerYCbCr` |
| G'MIC | G’MIC Montage | `eu.gmic.Montage` |
| G'MIC | G’MIC Morph Layers | `eu.gmic.MorphLayers` |
| G'MIC | G’MIC Morphological Filter | `eu.gmic.MorphologicalFilter` |
| G'MIC | G’MIC Mosaic | `eu.gmic.Mosaic` |
| G'MIC | G’MIC Multiscale Operator | `eu.gmic.MultiscaleOperator` |
| G'MIC | G’MIC Neon Lightning | `eu.gmic.NeonLightning` |
| G'MIC | G’MIC Newton Fractal | `eu.gmic.NewtonFractal` |
| G'MIC | G’MIC Noise Additive | `eu.gmic.NoiseAdditive` |
| G'MIC | G’MIC Noise Perlin | `eu.gmic.NoisePerlin` |
| G'MIC | G’MIC Noise Spread | `eu.gmic.NoiseSpread` |
| G'MIC | G’MIC Old Photograph | `eu.gmic.OldPhotograph` |
| G'MIC | G’MIC Old-Movie Stripes | `eu.gmic.OldMovieStripes` |
| G'MIC | G’MIC Oldschool 8bits | `eu.gmic.Oldschool8bits` |
| G'MIC | G’MIC Op Art | `eu.gmic.OpArt` |
| G'MIC | G’MIC Pack | `eu.gmic.Pack` |
| G'MIC | G’MIC Pack Sprites | `eu.gmic.PackSprites` |
| G'MIC | G’MIC Painting | `eu.gmic.Painting` |
| G'MIC | G’MIC Paper Texture | `eu.gmic.PaperTexture` |
| G'MIC | G’MIC Pen Drawing | `eu.gmic.PenDrawing` |
| G'MIC | G’MIC Pencil | `eu.gmic.Pencil` |
| G'MIC | G’MIC Pencil Portrait | `eu.gmic.PencilPortrait` |
| G'MIC | G’MIC Perspective | `eu.gmic.Perspective` |
| G'MIC | G’MIC Pixel Sort | `eu.gmic.PixelSort` |
| G'MIC | G’MIC Plaid | `eu.gmic.Plaid` |
| G'MIC | G’MIC Plasma | `eu.gmic.Plasma` |
| G'MIC | G’MIC Polar Transform | `eu.gmic.PolarTransform` |
| G'MIC | G’MIC Polaroid | `eu.gmic.Polaroid` |
| G'MIC | G’MIC Polka Dots | `eu.gmic.PolkaDots` |
| G'MIC | G’MIC Polygonize Delaunay | `eu.gmic.PolygonizeDelaunay` |
| G'MIC | G’MIC Polygonize Energy | `eu.gmic.PolygonizeEnergy` |
| G'MIC | G’MIC Pop Shadows | `eu.gmic.PopShadows` |
| G'MIC | G’MIC Poster Edges | `eu.gmic.PosterEdges` |
| G'MIC | G’MIC Posterize | `eu.gmic.Posterize` |
| G'MIC | G’MIC Puzzle | `eu.gmic.Puzzle` |
| G'MIC | G’MIC Quadrangle | `eu.gmic.Quadrangle` |
| G'MIC | G’MIC Quadtree Variations | `eu.gmic.QuadtreeVariations` |
| G'MIC | G’MIC Quick Copyright | `eu.gmic.QuickCopyright` |
| G'MIC | G’MIC Rain & Snow | `eu.gmic.RainSnow` |
| G'MIC | G’MIC Rainbow | `eu.gmic.Rainbow` |
| G'MIC | G’MIC Raindrops | `eu.gmic.Raindrops` |
| G'MIC | G’MIC Random | `eu.gmic.Random` |
| G'MIC | G’MIC Random Color Ellipses | `eu.gmic.RandomColorEllipses` |
| G'MIC | G’MIC Random Shade Stripes | `eu.gmic.RandomShadeStripes` |
| G'MIC | G’MIC Red-Eye Attenuation | `eu.gmic.RedEyeAttenuation` |
| G'MIC | G’MIC Reflection | `eu.gmic.Reflection` |
| G'MIC | G’MIC Relief Light | `eu.gmic.ReliefLight` |
| G'MIC | G’MIC Remove Hot Pixels | `eu.gmic.RemoveHotPixels` |
| G'MIC | G’MIC Resynthetize Texture FFT | `eu.gmic.ResynthetizeTextureFFT` |
| G'MIC | G’MIC Resynthetize Texture Patch-Based | `eu.gmic.ResynthetizeTexturePatchBased` |
| G'MIC | G’MIC Retinex | `eu.gmic.Retinex` |
| G'MIC | G’MIC Retro Fade | `eu.gmic.RetroFade` |
| G'MIC | G’MIC Ripple | `eu.gmic.Ripple` |
| G'MIC | G’MIC Rodilius | `eu.gmic.Rodilius` |
| G'MIC | G’MIC Rorschach | `eu.gmic.Rorschach` |
| G'MIC | G’MIC Sample Image | `eu.gmic.SampleImage` |
| G'MIC | G’MIC Satin | `eu.gmic.Satin` |
| G'MIC | G’MIC Scanlines | `eu.gmic.Scanlines` |
| G'MIC | G’MIC Seamcarve | `eu.gmic.Seamcarve` |
| G'MIC | G’MIC Seamless Turbulence | `eu.gmic.SeamlessTurbulence` |
| G'MIC | G’MIC Segmentation | `eu.gmic.Segmentation` |
| G'MIC | G’MIC Select-Replace Color | `eu.gmic.SelectReplaceColor` |
| G'MIC | G’MIC Selective Desaturation | `eu.gmic.SelectiveDesaturation` |
| G'MIC | G’MIC Self Glitching | `eu.gmic.SelfGlitching` |
| G'MIC | G’MIC Sepia | `eu.gmic.Sepia` |
| G'MIC | G’MIC Shade Bobs | `eu.gmic.ShadeBobs` |
| G'MIC | G’MIC Shadow Patch | `eu.gmic.ShadowPatch` |
| G'MIC | G’MIC Shapeism | `eu.gmic.Shapeism` |
| G'MIC | G’MIC Sharp Abstract | `eu.gmic.SharpAbstract` |
| G'MIC | G’MIC Sharpen Deblur | `eu.gmic.SharpenDeblur` |
| G'MIC | G’MIC Sharpen Gold-Meinel | `eu.gmic.SharpenGoldMeinel` |
| G'MIC | G’MIC Sharpen Inverse Diffusion | `eu.gmic.SharpenInverseDiffusion` |
| G'MIC | G’MIC Sharpen Multiscale | `eu.gmic.SharpenMultiscale` |
| G'MIC | G’MIC Sharpen Octave Sharpening | `eu.gmic.SharpenOctaveSharpening` |
| G'MIC | G’MIC Sharpen Richardson-Lucy | `eu.gmic.SharpenRichardsonLucy` |
| G'MIC | G’MIC Sharpen Shock Filters | `eu.gmic.SharpenShockFilters` |
| G'MIC | G’MIC Sharpen Texture | `eu.gmic.SharpenTexture` |
| G'MIC | G’MIC Sharpen Unsharp Mask | `eu.gmic.SharpenUnsharpMask` |
| G'MIC | G’MIC Shock Waves | `eu.gmic.ShockWaves` |
| G'MIC | G’MIC Sierpinski Triangle | `eu.gmic.SierpinskiTriangle` |
| G'MIC | G’MIC Simulate Film | `eu.gmic.SimulateFilm` |
| G'MIC | G’MIC Skeleton | `eu.gmic.Skeleton` |
| G'MIC | G’MIC Sketch | `eu.gmic.Sketch` |
| G'MIC | G’MIC Slice Luminosity | `eu.gmic.SliceLuminosity` |
| G'MIC | G’MIC Smooth Abstract | `eu.gmic.SmoothAbstract` |
| G'MIC | G’MIC Smooth Anisotropic | `eu.gmic.SmoothAnisotropic` |
| G'MIC | G’MIC Smooth Antialias | `eu.gmic.SmoothAntialias` |
| G'MIC | G’MIC Smooth Bilateral | `eu.gmic.SmoothBilateral` |
| G'MIC | G’MIC Smooth Diffusion | `eu.gmic.SmoothDiffusion` |
| G'MIC | G’MIC Smooth Guided | `eu.gmic.SmoothGuided` |
| G'MIC | G’MIC Smooth Mean-Curvature | `eu.gmic.SmoothMeanCurvature` |
| G'MIC | G’MIC Smooth Median | `eu.gmic.SmoothMedian` |
| G'MIC | G’MIC Smooth NL-Means | `eu.gmic.SmoothNLMeans` |
| G'MIC | G’MIC Smooth Patch-Based | `eu.gmic.SmoothPatchBased` |
| G'MIC | G’MIC Smooth Patch-PCA | `eu.gmic.SmoothPatchPCA` |
| G'MIC | G’MIC Smooth Perona-Malik | `eu.gmic.SmoothPeronaMalik` |
| G'MIC | G’MIC Smooth Selective Gaussian | `eu.gmic.SmoothSelectiveGaussian` |
| G'MIC | G’MIC Smooth Skin | `eu.gmic.SmoothSkin` |
| G'MIC | G’MIC Smooth Thin Brush | `eu.gmic.SmoothThinBrush` |
| G'MIC | G’MIC Smooth Total Variation | `eu.gmic.SmoothTotalVariation` |
| G'MIC | G’MIC Smooth Wavelets | `eu.gmic.SmoothWavelets` |
| G'MIC | G’MIC Snowflake | `eu.gmic.Snowflake` |
| G'MIC | G’MIC Solidify | `eu.gmic.Solidify` |
| G'MIC | G’MIC Solve Maze | `eu.gmic.SolveMaze` |
| G'MIC | G’MIC Sphere | `eu.gmic.Sphere` |
| G'MIC | G’MIC Spherize | `eu.gmic.Spherize` |
| G'MIC | G’MIC Split Details Alpha | `eu.gmic.SplitDetailsAlpha` |
| G'MIC | G’MIC Split Details Gaussian | `eu.gmic.SplitDetailsGaussian` |
| G'MIC | G’MIC Split Details Wavelets | `eu.gmic.SplitDetailsWavelets` |
| G'MIC | G’MIC Sponge | `eu.gmic.Sponge` |
| G'MIC | G’MIC Square to Circle | `eu.gmic.SquaretoCircle` |
| G'MIC | G’MIC Stained Glass | `eu.gmic.StainedGlass` |
| G'MIC | G’MIC Stamp | `eu.gmic.Stamp` |
| G'MIC | G’MIC Stars | `eu.gmic.Stars` |
| G'MIC | G’MIC Stencil | `eu.gmic.Stencil` |
| G'MIC | G’MIC Stereographic Projection | `eu.gmic.StereographicProjection` |
| G'MIC | G’MIC Streak | `eu.gmic.Streak` |
| G'MIC | G’MIC Stroke | `eu.gmic.Stroke` |
| G'MIC | G’MIC Stylize | `eu.gmic.Stylize` |
| G'MIC | G’MIC Super-Pixels | `eu.gmic.SuperPixels` |
| G'MIC | G’MIC Superformula | `eu.gmic.Superformula` |
| G'MIC | G’MIC Symmetric 2D Shape | `eu.gmic.Symmetric2DShape` |
| G'MIC | G’MIC Symmetrize | `eu.gmic.Symmetrize` |
| G'MIC | G’MIC Taquin | `eu.gmic.Taquin` |
| G'MIC | G’MIC Tetris | `eu.gmic.Tetris` |
| G'MIC | G’MIC Textured Glass | `eu.gmic.TexturedGlass` |
| G'MIC | G’MIC Thin Edges | `eu.gmic.ThinEdges` |
| G'MIC | G’MIC Tileable Rotation | `eu.gmic.TileableRotation` |
| G'MIC | G’MIC Tiled Isolation | `eu.gmic.TiledIsolation` |
| G'MIC | G’MIC Tiled Normalization | `eu.gmic.TiledNormalization` |
| G'MIC | G’MIC Tiled Parameterization | `eu.gmic.TiledParameterization` |
| G'MIC | G’MIC Tiled Random Shifts | `eu.gmic.TiledRandomShifts` |
| G'MIC | G’MIC Tiled Rotation | `eu.gmic.TiledRotation` |
| G'MIC | G’MIC Tiles to Layers | `eu.gmic.TilestoLayers` |
| G'MIC | G’MIC Tone Mapping | `eu.gmic.ToneMapping` |
| G'MIC | G’MIC Tone Mapping Fast | `eu.gmic.ToneMappingFast` |
| G'MIC | G’MIC Tones to Layers | `eu.gmic.TonestoLayers` |
| G'MIC | G’MIC Transfer Colors Histogram | `eu.gmic.TransferColorsHistogram` |
| G'MIC | G’MIC Transfer Colors PCA | `eu.gmic.TransferColorsPCA` |
| G'MIC | G’MIC Transfer Colors Variational | `eu.gmic.TransferColorsVariational` |
| G'MIC | G’MIC Truchet | `eu.gmic.Truchet` |
| G'MIC | G’MIC Tunnel | `eu.gmic.Tunnel` |
| G'MIC | G’MIC Turbulence | `eu.gmic.Turbulence` |
| G'MIC | G’MIC Twirl | `eu.gmic.Twirl` |
| G'MIC | G’MIC Upscale DCCI2x | `eu.gmic.UpscaleDCCI2x` |
| G'MIC | G’MIC Upscale Diffusion | `eu.gmic.UpscaleDiffusion` |
| G'MIC | G’MIC Upscale Scale2x | `eu.gmic.UpscaleScale2x` |
| G'MIC | G’MIC User-Defined | `eu.gmic.UserDefined` |
| G'MIC | G’MIC Vector Painting | `eu.gmic.VectorPainting` |
| G'MIC | G’MIC Vignette | `eu.gmic.Vignette` |
| G'MIC | G’MIC Visible Watermark | `eu.gmic.VisibleWatermark` |
| G'MIC | G’MIC Warhol | `eu.gmic.Warhol` |
| G'MIC | G’MIC Warp by Intensity | `eu.gmic.WarpbyIntensity` |
| G'MIC | G’MIC Water | `eu.gmic.Water` |
| G'MIC | G’MIC Wave | `eu.gmic.Wave` |
| G'MIC | G’MIC Weave | `eu.gmic.Weave` |
| G'MIC | G’MIC Whirl Drawing | `eu.gmic.WhirlDrawing` |
| G'MIC | G’MIC Whirls | `eu.gmic.Whirls` |
| G'MIC | G’MIC Wind | `eu.gmic.Wind` |
| G'MIC | G’MIC Zoom | `eu.gmic.Zoom` |
| Natron | Backdrop | `fr.inria.built-in.BackDrop` |
| Natron | DiskCache | `fr.inria.built-in.DiskCache` |
| Natron | Dot | `fr.inria.built-in.Dot` |
| Natron | Group | `fr.inria.built-in.Group` |
| Natron | Input | `fr.inria.built-in.Input` |
| Natron | JoinViews | `fr.inria.built-in.JoinViews` |
| Natron | OneView | `fr.inria.built-in.OneView` |
| Natron | Output | `fr.inria.built-in.Output` |
| Natron | Precomp | `fr.inria.built-in.Precomp` |
| Natron | Read | `fr.inria.built-in.Read` |
| Natron | Roto | `fr.inria.built-in.Roto` |
| Natron | RotoPaint | `fr.inria.built-in.RotoPaint` |
| Natron | Tracker | `fr.inria.built-in.Tracker` |
| Natron | Write | `fr.inria.built-in.Write` |
| OpenFX | Absminus | `net.sf.openfx.MergeDifference` |
| OpenFX | Add | `net.sf.openfx.AddPlugin` |
| OpenFX | AdjustRoD | `net.sf.openfx.AdjustRoDPlugin` |
| OpenFX | Anaglyph | `net.sf.openfx.anaglyphPlugin` |
| OpenFX | AngleBlur | `fr.inria.AngleBlur` |
| OpenFX | AppendClip | `net.sf.openfx.AppendClip` |
| OpenFX | Card3D | `net.sf.openfx.Card3D` |
| OpenFX | CheckerBoard | `net.sf.openfx.CheckerBoardPlugin` |
| OpenFX | ChromaKeyer | `net.sf.openfx.ChromaKeyerPlugin` |
| OpenFX | Clamp | `net.sf.openfx.Clamp` |
| OpenFX | ClipTest | `net.sf.openfx.ClipTestPlugin` |
| OpenFX | ColorBars | `net.sf.openfx.ColorBars` |
| OpenFX | ColorCorrect | `net.sf.openfx.ColorCorrectPlugin` |
| OpenFX | ColorLookup | `net.sf.openfx.ColorLookupPlugin` |
| OpenFX | ColorMatrix | `net.sf.openfx.ColorMatrixPlugin` |
| OpenFX | ColorSuppress | `net.sf.openfx.ColorSuppress` |
| OpenFX | ColorWheel | `net.sf.openfx.ColorWheel` |
| OpenFX | Constant | `net.sf.openfx.ConstantPlugin` |
| OpenFX | ContactSheet | `net.sf.openfx.ContactSheetOFX` |
| OpenFX | CopyRectangle | `net.sf.openfx.CopyRectanglePlugin` |
| OpenFX | CornerPin | `net.sf.openfx.CornerPinPlugin` |
| OpenFX | CornerPinMasked | `net.sf.openfx.CornerPinMaskedPlugin` |
| OpenFX | Crop | `net.sf.openfx.CropPlugin` |
| OpenFX | Deinterlace | `net.sf.openfx.Deinterlace` |
| OpenFX | DenoiseSharpen | `net.sf.openfx.DenoiseSharpen` |
| OpenFX | Despill | `net.sf.openfx.Despill` |
| OpenFX | Difference | `net.sf.openfx.DifferencePlugin` |
| OpenFX | DirBlur | `net.sf.openfx.DirBlur` |
| OpenFX | Dissolve | `net.sf.openfx.DissolvePlugin` |
| OpenFX | DropShadow | `fr.inria.DropShadow` |
| OpenFX | EdgeBlur | `fr.inria.EdgeBlur` |
| OpenFX | Fill | `fr.inria.Fill` |
| OpenFX | FrameBlend | `net.sf.openfx.FrameBlend` |
| OpenFX | FrameHold | `net.sf.openfx.FrameHold` |
| OpenFX | FrameRange | `net.sf.openfx.FrameRange` |
| OpenFX | Gamma | `net.sf.openfx.GammaPlugin` |
| OpenFX | Glow | `fr.inria.Glow` |
| OpenFX | GodRays | `net.sf.openfx.GodRays` |
| OpenFX | Grade | `net.sf.openfx.GradePlugin` |
| OpenFX | HSIToRGB | `net.sf.openfx.HSIToRGB` |
| OpenFX | HSLToRGB | `net.sf.openfx.HSLToRGB` |
| OpenFX | HSVTool | `net.sf.openfx.HSVToolPlugin` |
| OpenFX | HSVToRGB | `net.sf.openfx.HSVToRGB` |
| OpenFX | HueCorrect | `net.sf.openfx.HueCorrect` |
| OpenFX | HueKeyer | `net.sf.openfx.HueKeyer` |
| OpenFX | IDistort | `net.sf.openfx.IDistort` |
| OpenFX | ImageStatistics | `net.sf.openfx.ImageStatistics` |
| OpenFX | In | `net.sf.openfx.MergeIn` |
| OpenFX | Invert | `net.sf.openfx.Invert` |
| OpenFX | Keyer | `net.sf.openfx.KeyerPlugin` |
| OpenFX | KeyMix | `net.sf.openfx.KeyMix` |
| OpenFX | LabToRGB709 | `net.sf.openfx.LabToRGB709` |
| OpenFX | LabToXYZ | `net.sf.openfx.LabToXYZ` |
| OpenFX | LayerContactSheet | `net.sf.openfx.LayerContactSheetOFX` |
| OpenFX | LensDistortion | `net.sf.openfx.LensDistortion` |
| OpenFX | LightWrap | `fr.inria.LightWrap` |
| OpenFX | Log2Lin | `net.sf.openfx.Log2Lin` |
| OpenFX | Matte | `net.sf.openfx.MergeMatte` |
| OpenFX | MatteMonitor | `net.sf.openfx.MatteMonitorPlugin` |
| OpenFX | Max | `net.sf.openfx.MergeMax` |
| OpenFX | Merge | `net.sf.openfx.MergePlugin` |
| OpenFX | Min | `net.sf.openfx.MergeMin` |
| OpenFX | Mirror | `net.sf.openfx.Mirror` |
| OpenFX | MixViews | `net.sf.openfx.mixViewsPlugin` |
| OpenFX | Multiply | `net.sf.openfx.MergeMultiply` |
| OpenFX | Multiply | `net.sf.openfx.MultiplyPlugin` |
| OpenFX | NoOp | `net.sf.openfx.NoOpPlugin` |
| OpenFX | NoTimeBlur | `net.sf.openfx.NoTimeBlurPlugin` |
| OpenFX | OCIOCDLTransform | `fr.inria.openfx.OCIOCDLTransform` |
| OpenFX | OCIOColorSpace | `fr.inria.openfx.OCIOColorSpace` |
| OpenFX | OCIODisplay | `fr.inria.openfx.OCIODisplay` |
| OpenFX | OCIOFileTransform | `fr.inria.openfx.OCIOFileTransform` |
| OpenFX | OCIOLogConvert | `fr.inria.openfx.OCIOLogConvert` |
| OpenFX | OCIOLookTransform | `fr.inria.openfx.OCIOLookTransform` |
| OpenFX | OpenRaster | `fr.inria.openfx.OpenRaster` |
| OpenFX | Out | `net.sf.openfx.MergeOut` |
| OpenFX | PIK | `net.sf.openfx.PIK` |
| OpenFX | PIKColor | `fr.inria.PIKColor` |
| OpenFX | PLogLin | `net.sf.openfx.PLogLin` |
| OpenFX | Plus | `net.sf.openfx.MergePlus` |
| OpenFX | Position | `net.sf.openfx.Position` |
| OpenFX | Premult | `net.sf.openfx.Premult` |
| OpenFX | Quantize | `net.sf.openfx.Quantize` |
| OpenFX | Radial | `net.sf.openfx.Radial` |
| OpenFX | Ramp | `net.sf.openfx.Ramp` |
| OpenFX | Rand | `net.sf.openfx.Noise` |
| OpenFX | ReadCDR | `fr.inria.openfx.ReadCDR` |
| OpenFX | ReadFFmpeg | `fr.inria.openfx.ReadFFmpeg` |
| OpenFX | ReadKrita | `fr.inria.openfx.ReadKrita` |
| OpenFX | ReadMisc | `fr.inria.openfx.ReadMisc` |
| OpenFX | ReadOIIO | `fr.inria.openfx.ReadOIIO` |
| OpenFX | ReadPDF | `fr.inria.openfx.ReadPDF` |
| OpenFX | ReadPFM | `fr.inria.openfx.ReadPFM` |
| OpenFX | ReadPNG | `fr.inria.openfx.ReadPNG` |
| OpenFX | Rectangle | `net.sf.openfx.Rectangle` |
| OpenFX | Reformat | `net.sf.openfx.Reformat` |
| OpenFX | Resize | `fr.inria.openfx.OIIOResize` |
| OpenFX | Retime | `net.sf.openfx.Retime` |
| OpenFX | RGB709ToLab | `net.sf.openfx.RGB709ToLab` |
| OpenFX | RGB709ToXYZ | `net.sf.openfx.RGB709ToXYZ` |
| OpenFX | RGBToHSI | `net.sf.openfx.RGBToHSI` |
| OpenFX | RGBToHSL | `net.sf.openfx.RGBToHSL` |
| OpenFX | RGBToHSV | `net.sf.openfx.RGBToHSV` |
| OpenFX | RGBToYCbCr601 | `net.sf.openfx.RGBToYCbCr601` |
| OpenFX | RGBToYCbCr709 | `net.sf.openfx.RGBToYCbCr709` |
| OpenFX | RGBToYPbPr601 | `net.sf.openfx.RGBToYPbPr601` |
| OpenFX | RGBToYPbPr709 | `net.sf.openfx.RGBToYPbPr709` |
| OpenFX | RGBToYUV601 | `net.sf.openfx.RGBToYUV601` |
| OpenFX | RGBToYUV709 | `net.sf.openfx.RGBToYUV709` |
| OpenFX | RotoMerge | `net.sf.openfx.MergeRoto` |
| OpenFX | RunScript | `fr.inria.openfx.RunScript` |
| OpenFX | Saturation | `net.sf.openfx.SaturationPlugin` |
| OpenFX | Screen | `net.sf.openfx.MergeScreen` |
| OpenFX | SeExpr | `fr.inria.openfx.SeExpr` |
| OpenFX | SeExprSimple | `fr.inria.openfx.SeExprSimple` |
| OpenFX | SeGrain | `net.sf.openfx.SeGrain` |
| OpenFX | SeNoise | `net.sf.openfx.SeNoise` |
| OpenFX | Shadertoy | `net.sf.openfx.Shadertoy` |
| OpenFX | Shuffle | `net.sf.openfx.ShufflePlugin` |
| OpenFX | SideBySide | `net.sf.openfx.sideBySidePlugin` |
| OpenFX | SlitScan | `net.sf.openfx.SlitScan` |
| OpenFX | Solid | `net.sf.openfx.Solid` |
| OpenFX | SpriteSheet | `net.sf.openfx.SpriteSheet` |
| OpenFX | STMap | `net.sf.openfx.STMap` |
| OpenFX | Switch | `net.sf.openfx.switchPlugin` |
| OpenFX | TimeBlur | `net.sf.openfx.TimeBlur` |
| OpenFX | TimeDissolve | `net.sf.openfx.TimeDissolvePlugin` |
| OpenFX | TimeOffset | `net.sf.openfx.timeOffset` |
| OpenFX | Transform | `net.sf.openfx.TransformPlugin` |
| OpenFX | TransformMasked | `net.sf.openfx.TransformMaskedPlugin` |
| OpenFX | Unpremult | `net.sf.openfx.Unpremult` |
| OpenFX | VectorToColor | `net.sf.openfx.VectorToColorPlugin` |
| OpenFX | WriteFFmpeg | `fr.inria.openfx.WriteFFmpeg` |
| OpenFX | WriteOIIO | `fr.inria.openfx.WriteOIIO` |
| OpenFX | WritePFM | `fr.inria.openfx.WritePFM` |
| OpenFX | WritePNG | `fr.inria.openfx.WritePNG` |
| OpenFX | xyYToXYZ | `net.sf.openfx.xyYToXYZ` |
| OpenFX | XYZToLab | `net.sf.openfx.XYZToLab` |
| OpenFX | XYZToRGB709 | `net.sf.openfx.XYZToRGB709` |
| OpenFX | XYZToxyY | `net.sf.openfx.XYZToxyY` |
| OpenFX | YCbCrToRGB601 | `net.sf.openfx.YCbCrToRGB601` |
| OpenFX | YCbCrToRGB709 | `net.sf.openfx.YCbCrToRGB709` |
| OpenFX | YPbPrToRGB601 | `net.sf.openfx.YPbPrToRGB601` |
| OpenFX | YPbPrToRGB709 | `net.sf.openfx.YPbPrToRGB709` |
| OpenFX | YUVToRGB601 | `net.sf.openfx.YUVToRGB601` |
| OpenFX | YUVToRGB709 | `net.sf.openfx.YUVToRGB709` |
| OpenFX | ZMask | `fr.inria.ZMask` |
| OpenFX | ZRemap | `fr.inria.ZRemap` |
