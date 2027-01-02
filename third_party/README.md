# third_party

外から持ってきたソースです。ここにあるものは、ここに書いた以外は手を加えていません。

## usd-brep/(SMLib と SM_API)

- 出どころ: https://github.com/NVIDIA-Omniverse/usd-brep の 1.0.0(commit c9c5979)
- 入れたもの: `source/SMLib/{inc,src}` と `source/SM_API/{inc,src}` だけ(premake5.lua は除いた)、`LICENSE`、`VERSION`
- 入れていないもの: OCCT(LGPL)を使う STEP の読み書き(`OCCT_BREP_*`)、OpenUSD を使う部分、Python の GUI
- 許諾: Apache License 2.0(`usd-brep/LICENSE`)。Copyright (c) 2020-2026, NVIDIA CORPORATION & AFFILIATES.
- ビルド: `crates/smlib-sys` が cc で静的ライブラリにする

## smlibpy-patches/

- 出どころ: https://github.com/awv-informatik/smlibpy の commit 3695509、`third_party/patches/SMLib/src`
- 中身: SMLib の 2 つのファイル(`SmVertex.cpp`、`SmProtoTopology.cpp`)の不具合を直した写し。ビルドでは同じ名前の元のファイルの代わりに使う
  (1.0.0 のブーリアンは、これが無いと解放済みのメモリに書き込む)
- 許諾: 写しそのものは元と同じ Apache License 2.0(変えた所はファイルの先頭と `smlibpy patch` の注記)。smlibpy は MIT(`smlibpy-patches/LICENSE`)
- 直した中身の説明: `smlibpy-patches/README-upstream.md`(smlibpy の原文)
- このリポジトリで足した直し(印 `kie-monobench patch`、ファイルの先頭に説明): `SmProtoTopology.cpp` の `GlueCoincidentBrepVertices` は、重なった 2 つの頂点を結ぶ辺のうち先の辺で相手の頂点を消した(縮めた・つないだ)後は、残りの辺でその頂点をもう一度つながない。つなぐと消えた頂点を読み、時々落ちる(縦の辺を壁より少し大きく丸めた箱の上を開けるシェル)。確かめ方は `kmb-solid` の試験 `shell_round_a_fillet_as_thick_as_the_wall_keeps_the_wall` を `--exact … --nocapture` で 1 つずつ何十回か流し、落ちないこと(valgrind やアドレスの検査つきでは落ちる道を通らないので使えない)。`CombineProtoEdge` は辺をまとめる時に、重なりの相手の表をまとめた先の辺へ付け替え、`SplitIntersectingProtoEdges` は渡された辺を消したらそこで止まる。元は消えた辺が表に残り、解放済みの辺を読んで落ちる。ほとんど直線の弧を回した面のオフセットで起きる。確かめ方は `kmb-solid` の試験 `revolving_and_offsetting_a_nearly_straight_arc_is_exact`。`CombineProtoEdge` は、重なる面の縁の一覧に載った辺もまとめた先の辺へ付け替える。元は消えた辺が一覧に残り、面を分ける時(`UpdateFaces`)に解放済みの辺を読んで落ちる。軸がほぼそろい、一部が重なった円柱どうしで起きる。確かめ方は `kmb-kernel-smlib` の試験 `an_intersection_line_merged_into_another_leaves_the_coincident_face`。`ResolveOverlappingProtoEdges` は、消す辺を、重なる面の縁の一覧の全部から外す。元は初めに見つけた 1 枚からだけ外すので、ほかの面の一覧に消えた辺が残り、`UpdateFaces` が解放済みの辺を読んで落ちる。中をくり抜いた箱の外の面を、壁の厚さを越えて内へオフセットする時に時々起きる。確かめ方は `kmb-solid` の試験 `moving_a_wall_past_its_cavity_does_not_crash`。`SmEdgeDefinition::Imprint` は、交わりの線を辺として刻む途中で失敗した時、もう辺が受け取った曲線を消さない。元は辺を立体に入れた後の失敗でも曲線を消すので、残った辺が解放済みの曲線を指して落ちる。太い台の上に壁の 2 倍より細い台を重ねた箱のシェルで、ごくまれに起きる。毎回起こす試験は無い。確かめ方は、置く場所をばらし、解放した所を印で埋めて使い回さない malloc を挟み、このシェルを 1 回ずつ別のプロセスで 1,000 回流すこと。smlibpy の版を上げる時はこの印の所も移す

## smlib-patches/(このリポジトリで直した SMLib)

- 出どころ: usd-brep 1.0.0(commit c9c5979)の `source/SMLib/src` のファイルを直した写し。ビルドでは同じ名前の元のファイルの代わりに、環境変数によらずいつも使う(`crates/smlib-sys/build.rs`)
- 許諾: 元と同じ Apache License 2.0(`usd-brep/LICENSE`)。変えた所はファイルの先頭の説明と `kie-monobench patch` の印
- `SmOffsetExecutive.cpp`: シェルで元の形に近すぎる面を消す時(`RemoveExcessFaces`)に、元の形と動かした面を結ぶ表から消した面を外す。外さないと、続く `PiecewiseMerge` が解放済みの面を読む。厚みが内接半径以上の閉じたシェル(10 の立方体を厚さ 5 で、など)で起き、Linux では読めてしまうので通るが、Windows では落ちる(0xc0000005)。確かめ方は valgrind で `kmb-kernel-smlib` の試験 `shell_thicker_than_the_inradius_is_refused` を流し、解放済みの読み込み(Invalid read)が出ないこと。もう 1 つ、動かした面を延ばす長さ(元は動かす距離の 5 倍)を、動かすと面どうしが離れる辺のうちいちばん鋭い物に合わせて増やす。元は鋭い角で折り返す丸い管のシェルで届かず、縁が離れたまま閉じた立体として返り、体積が違う。確かめ方は `kmb-solid` の試験 `shells_of_bent_sweeps_keep_the_wall`
- `SmPrimitiveCreation.cpp`: 壁を傾けた押し出し(`CreateTaperExtrude`)で先のふたの面を作れなかった時に、どの辺の物にもなっていない曲線だけを消す。元は縁の曲線を全部消し、途中まで作った面の辺が持つ曲線を 2 度消していた。輪郭の細い所の壁が出会ったすぐ先の高さで起き、Linux でも落ちる(SIGSEGV)。確かめ方は valgrind で `kmb-kernel-smlib` の試験 `a_drafted_extrude_past_its_neck_says_where_it_closes` を流し、解放済みの読み書きが出ないこと
- `SmTrimSrfCache.cpp`: 面を細かく分けた木を作る関数(`BuildTree`)が途中で失敗しても、作る間だけ使う部品を片付け、木からの指し先を元の面へ付け替える。元は失敗の道で飛ばしていたので、残った木を次の計算が使って空の指し先を読む。わずかに傾いて接する輪と筒の結合で落ちる。確かめ方は `kmb-kernel-smlib` の試験 `a_ring_and_a_slightly_tilted_tube_do_not_crash`
- `SmMerge.cpp`: ブーリアンの仕上げ(`BooleanPostProcess`)で、初めに控えた辺・頂点のうち途中で消えた物を、立体が今持つ辺・頂点に入っているかで見分ける。元は消えた頂点の中身を読んで見分けていた。確かめ方は `kmb-kernel-smlib` の試験 `nearly_touching_cylinders_and_tubes_do_not_crash`
- `SmMerge.cpp`(もう 1 か所): 残す面と消す面を決めた後(`ManifoldBoolean`)に、決め方が面のほかの場所と食い違わないかを確かめ、食い違えば `SM_ERR_BAD_INTERSECTIONS` で止める。元は、交わりの線で囲まれた面の一続きを線 1 本の所だけで「相手の中か外か」に決めるので、ほぼ接する形で交わりの線が閉じないと、立体が丸ごと残るか消えるかした形を成功として返す。確かめ方は `kmb-kernel-smlib` の試験 `an_open_intersection_does_not_keep_or_drop_a_whole_solid`・`faces_beside_a_closed_intersection_agree_with_each_other`
- `SmMerge.cpp`(もう 1 か所): 同じ確かめで、相手の外形の箱の外にある縁が「相手の中」として扱われていないかも見る。元は、交わりの線が 1 周まるごと足りず、残りの線が閉じている時に、違う体積の立体を成功として返す。確かめ方は `kmb-kernel-smlib` の試験 `a_whole_missing_intersection_loop_is_noticed`
- `SmFace.cpp`: 面積・体積の積分(`ComputePreciseProperties`)で、面の継ぎ目を飛び越えるだけの線を縁として数えない。元は、継ぎ目の辺が無い円柱や輪の面で、形は正しいのに体積が違う。縁が v の向きに進む所で前の値を使い回していたのも直した。確かめ方は `kmb-kernel-smlib` の試験 `a_face_left_across_its_seam_has_the_right_volume`
- `SmBrep.cpp`: 3 か所。辺を縮めて頂点にする時(`SqueezeEdge`)、辺 1 本だけの縁を頂点の縁に変えるのを 1 度だけにする。面を消す時(`DeleteFace`)、離れた塊の数え方で 1 点だけになった頂点を 2 重に引かず、塊ごとに殻を分ける。輪になった 1 本の辺だけでつながった 2 枚の面をその辺を消して 1 枚にする時(`DeleteEdge`)、頂点を残す面の縁へ付ける。元は消す面の縁へ付けることがあった。壁の 2 倍より細い台の載った箱のシェルで、つぶれた面の辺をまとめる時に起きる。どれも、残った物が解放済みの縁か殻を指して落ちていた。確かめ方は `kmb-kernel-smlib` の試験 `edges_squeezed_to_a_vertex_do_not_crash`・`a_face_deleted_between_separate_pieces_does_not_crash`・`deleting_the_only_edge_of_two_faces_leaves_the_vertex_on_the_kept_face`
- `SmTopologyIntersector.cpp`: 近い頂点をまとめて辺が縮んで消えた時(`FixGaps`)、片方の立体だけで消えた辺も、2 つの立体の辺を結ぶ表から外す。元は両方で消えた時だけ外すので、残った組から解放済みの辺を読んで落ちる。確かめ方は `kmb-kernel-smlib` の試験 `an_edge_squeezed_on_one_side_only_does_not_crash`
- `SmTopologyIntersector.cpp`(もう 1 か所): 辺を相手の立体に刻む途中で失敗した時も(`IIREdgeBrep`)、それまでに頂点を消したことを印に残す。元は失敗の時に印を付けないので、呼び出し側(`SmMerge.cpp` の `ManifoldBoolean`)が控えた頂点を集め直さず、解放済みの頂点を読んで落ちる。軸がほぼそろい、一部が重なった円柱どうしで起きる。確かめ方は `kmb-kernel-smlib` の試験 `a_vertex_deleted_before_a_failed_imprint_is_not_read_again`
- `SmSurface.cpp`: 面の 4 本の縁の曲線を作る関数(`CreateNaturalUVTrimCurves`)が途中で失敗した時、返す表も空にする。元は作った曲線を消しても表に残すので、失敗を見ずに使う呼び出し側(`SmPlane::CoincidenceCheck` など)が消えた曲線を読み、もう一度消して落ちる。壁の 2 倍より細い台の載った箱のシェルで、つぶれた面の縁を作れない時に起きる。確かめ方は `kmb-solid` の試験 `shell_of_a_box_with_a_thin_boss_does_not_crash`
- `SmCurveClass.cpp`: 2 つの面の交わりの線の区切りをそろえる時(`sm_FixProblemsBySqueezing`)、残った区間が 1 つだけなら消さず、誤りを返す。元は区間が 1 つも無くなり、続く `FindInterval` が配列の前を読んで、壊れたつながりのまま先へ進み、後で落ちる。線の全体が 1 つの頂点の許容差に収まる時に起き、幅が壁の 2 倍の台の上に台が載った箱のシェルでは、つぶれた台の跡の頂点の許容差が台の対角線の長さになる。計算の最後の桁で道筋が変わり、`CXXFLAGS=-march=x86-64-v3`(積和をまとめて丸める命令)で組み立てると必ず落ち、付けなければ通る。確かめ方は、この設定で `kmb-kernel-smlib` の試験 `thin_bosses_stay_solid_and_wide_ones_do_not` を流すこと
- `SmFilletGeom.cpp`: 丸めの接する線と隣の縁の交点が見つからない時(`CalcRailIntEdgeuse` の中)、丸めの面を延ばす倍率を見つかるまで 2 倍にする(6 回まで)。元は 1 度だけ 2 倍にするので、両端が斜めに開く短い辺を、辺の長さの 2 倍ほどまでしか丸められない。確かめ方は `kmb-solid` の試験 `an_edge_between_two_slanted_faces_is_cut_to_its_ends`
- `SmFilletGeom.cpp`(もう 1 か所): 丸めの面を作る時(`MakeFaceBrep`)、縁の曲線を作れていなければ失敗を返す。元は無い曲線を読んで、アプリごと落ちる(半分に割った円錐の細い端の角で、上の縁 2 本と平面の側の縁を一緒に面取りする形)。確かめ方は `kmb-solid` の試験 `a_flat_on_a_cone_keeps_the_side_that_was_asked`
- `SmFilletSolver.cpp`: 円弧の縁の丸めの面を作る時(`CalcTorusFilletGeom`)、円弧の張る角度をそのまま使う。元は、始めの点から測った角度から、円弧が円の上で始まる角度をもう一度引くので、溝で切れた軸の縁のように円の途中から始まる円弧では面が短く、作れない。あわせて、閉じていない円弧の縁の面取りも、面を追跡で近似せず、線を回した円錐の面にする。元は円弧が円柱の継ぎ目で切れる縁で、作れないか、閉じた立体のまま違う体積の形を返す。浅い折れ(10° まで)で隣の縁へ続く円弧だけは、円錐の面では隣の面取りとの境目が閉じないので、追跡の面のままにする(試験は `kmb-samples` の `matrix_fillet_chamfer`)。確かめ方は `kmb-solid` の試験 `rim_of_a_shaft_cut_by_a_key_groove` と `arcs_of_a_flat_cut_across_a_shaft`
- `SmFilletStandardSolver.cpp`: 途中で変わる半径の丸めで、辺の線を範囲の外へ延ばせない時(`SmVariableRadiusFS::SetExtensionFlags`)、延ばさずに進む。元は延ばした線が無いまま次の延長を呼んで落ちる。確かめ方は `kmb-samples` の試験 `matrix_reference_3d`
- 上の写しの試験は、メモリの置かれ方で落ちるかが変わる。valgrind の下では道筋が変わって出ないことがあるので、直しを外した時と入れた時で同じ試験を 20 回ずつ流して比べる
- `SmExtent1d.cpp`: 周期のある区間へ値を戻す時(`PeriodicWrap`)、周期の 1000 倍を超えて離れた値は割り算の余りで 1 度に戻す。元は周期を 1 つずつ足し引きするので、何十億周期も離れた値で 1 回に数十秒かかり、それを何度も呼んで計算が終わらない。ほぼ平行に触れる曲線の交点を解く時に、次の候補がそこまで飛ぶ。確かめ方は `kmb-kernel-smlib` の試験 `nearly_touching_pairs_finish_when_a_step_lands_far_away` が 1 秒ほどで終わること(直しを外すと何分たっても終わらない)
- 外す時: 上流が同じ直しを入れた版に上げたら、写しを消す

## truck-shapeops/(truck のブーリアン)

- 出どころ: crates.io の truck-shapeops 0.4.0(https://github.com/ricosjp/truck 。上流の master 78d699b、2026-10-19 も同じ所は変わっていない)
- 入れたもの: `src`、`README.md`、`Cargo.toml`(例と開発用の依存は外した)、`LICENSE`(上流のもの)
- 許諾: Apache License 2.0(`truck-shapeops/LICENSE`)。Copyright (c) RICOS Co. Ltd.
- 使い方: ワークスペースの `Cargo.toml` の `[patch.crates-io]` で crates.io の物の代わりに当てる(Kie 2026-10-20 承認)。ワークスペースの部品にはしない(`exclude`)
- 変えた所(印 `jisaku-cadcam:`)は 2 つ。1 つ目は `src/lib.rs` の `#![cfg_attr(not(debug_assertions), deny(warnings))]` を外したこと。crates.io の依存は `--cap-lints` で警告が抑えられるが、パスで当てた写しは抑えられない。そのため release のビルドだけで、上流にもある「使われていない `Alternative`」がエラーになった(2026-10-20、PC のアプリの作り直しで発覚)。2 つ目は `src/transversal/integrate/mod.rs` の `ShellRegion`。相手と交わらない殻の面の内外を光線で数える時、上流は網(曲面の向きのまま)だけで数えるので、`not()` で向きを裏返した殻(引き算の道具、向きを直した回転体)を逆に数え、内向きの殻(空洞)を中身と読んでいた。面の向きに沿って数え、内向きの殻は外側を中身とする。これが無いと、中に浮いた道具を引く(空洞を作る)と内部エラーか空の結果になり、空洞の横の切り取り・交差も壊れる(試験は jc-contract の `boolean_beside_a_sealed_void_keeps_the_body`・`revolved_body_with_a_void_cuts_beside_it`)
- `Cargo.toml` の truck-meshalgo は既定の機能 "vtk" を外した(印 `jisaku-cadcam:`)。VTK 形式の読み書きは使わず、入れると古い quick-xml と lz4_flex(既知の脆弱性あり)が入るため(2026-10-25)
- 外す時: 上流が同じ直しを入れた版が出たら、この写しと `[patch.crates-io]` を消し、`cargo test -p jc-kernel-truck` を通す

## 更新のしかた

1. usd-brep の新しい版の `source/SMLib` と `source/SM_API` の `inc`・`src` で置き換える
2. 上流で直った不具合の写しを `smlibpy-patches/`(`README-upstream.md` の「Dropping a patch」)と `smlib-patches/` から消す
3. `cargo test -p jc-kernel-smlib` と、ワークスペース全体の試験を通す
