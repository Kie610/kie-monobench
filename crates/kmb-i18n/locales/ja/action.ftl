### 操作の名前と説明(ツールバー・ファイルのメニュー・コマンド検索・右クリックに出る)
### ID は操作の ID の「.」と「_」を「-」にして頭に action- を付けた物。説明は後ろに -tip。
### 日本語はモジュールが付けた名前と同じにする(kmb-ui の試験が比べる)。

## アニメーション

action-anim-appearance = 外観
action-anim-appearance-tip = 選んだ部品の外観を、段の長さをかけて替える段を足す(設計の外観は変えない)。外観は段の帯で選び直す
action-anim-auto-explode-all = 自動分解: すべてのレベル
action-anim-auto-explode-all-tip = 選んだ部品の中を、前の段の後の位置から自動で離し、中の部品も順に分ける(未選択なら設計の全体)。ワンステップか順次、トレイルライン、分解の目盛を選んで OK
action-anim-auto-explode-one = 自動分解: 1 レベル
action-anim-auto-explode-one-tip = 選んだ部品の直下を、前の段の後の位置から自動で離す(未選択なら設計の全体)。ワンステップか順次、トレイルライン、分解の目盛を選んで OK
action-anim-drive = ジョイントの動き
action-anim-drive-tip = ジョイントの値を下限から上限へ動かす段を足す(上下限が無ければ回転は 90 度、スライダは部品の長さ)。値と長さは段の帯で直す
action-anim-explode = 分解の移動
action-anim-explode-tip = 部品を向きと距離で動かす段を、段の帯の最後に足す: 部品の面 → 向きの矢印 → 距離。設計の形は変えない
action-anim-view = ビュー
action-anim-view-tip = 今の視点へ動かす段を、段の帯の最後に足す(前のビューの段の視点から動く)。段の帯の「記録」を入れると、視点を動かし終えるたびに足す
action-anim-visibility = 表示/非表示
action-anim-visibility-tip = 選んだ部品を段の始めに隠す(隠れていれば見せる)段を、段の帯の最後に足す。部品を選んでから押すか、押してから面をクリック

## 組立

action-asm-bom = 部品表
action-asm-bom-tip = 部品ごとの数・材料・寸法(長さ×幅×厚さ)・体積・質量の表。出す列は表の「列」で選ぶ。同じ寸法と材料の物はまとめて数える
action-asm-bom-csv = 部品表の書き出し…
action-asm-bom-csv-tip = 部品表を CSV(表計算ソフトで開ける)に書き出す
action-asm-mass-props = 質量特性
action-asm-mass-props-tip = 組立全体・部品ごと・剛性グループごとの質量・重心・慣性モーメント(主慣性)の表。慣性は各行の重心のまわり
action-asm-contact-reach = 当たるまでの値
action-asm-contact-reach-tip = ジョイントを今の値から動かす先まで動かすと、接触セットの相手にどの値で当たるかと、あといくつ動けるかを答える(形は変えない)
action-asm-contacts = 接触セットを有効にする
action-asm-contacts-tip = ジョイントの部品を引く時に、接触セットの相手で止めるかを切り替える(ブラウザの「接触セット」の目でセットごとにも切れる)
action-asm-fastener = 規格部品
action-asm-fastener-tip = 穴にねじ・ナット・座金・玉軸受を挿す: 穴の口の面 → 穴の口の円(いくつでも)→ Enter。呼びは穴の径から選び、種類と長さは後で変えられる。部品表に数が出る
action-asm-place-occurrence = 部品をもう 1 つ置く
action-asm-place-occurrence-tip = 選んだ部品を形を写さずにもう 1 つ置く(出現)。元を直すと全部が変わり、部品表では同じ部品として数える。出現の部品は「独立した部品にする」で元から切り離せる
action-asm-occurrence-detach = 独立した部品にする
action-asm-occurrence-detach-tip = 出現の部品を、今の形を写した普通の部品にする。以後は元を直しても変わらない
action-asm-occurrence-sync = 元にそろえる
action-asm-occurrence-sync-tip = 元の部品に後から足したボディを、出現の部品にも同じ置き方で足す
action-asm-interference = 干渉
action-asm-interference-tip = 見えているボディどうしの重なりを調べ、組ごとの体積を表に、重なった所を 3D に赤で出す(ジョイントで動かした位置のまま)。「一致した面を含める」で、面で接するだけの組も出す
action-asm-joint = 位置のままのジョイント
action-asm-joint-tip = 置いた位置のまま部品をつなぐ: 動かす部品の面 → 軸(円か辺)→ 土台の部品の面。値で動かせる
action-asm-joints = ジョイントの一覧
action-asm-joints-tip = ジョイントごとに、種類・動く部品・土台・一緒に動くボディ・軸・今の値を表に出す(AI が組立を読む時にも使う)
action-asm-link-insert = リンクで挿入…
action-asm-link-insert-tip = 別のファイルの部品を、元とつながったまま挿入する。元を直すと印が出て、部品の右クリックで最新にできる
action-asm-link-relink = 元のファイルを選び直す…
action-asm-link-relink-tip = 移した・差し替えた元のファイルを選んで、写しを差し替える。同じ名前のボディは付いて来て、見つからないボディは知らせる(取り消せる)
action-asm-gear-mesh = 歯車をかみ合わせる
action-asm-gear-mesh-tip = 2 つの歯車のモジュール・圧力角・軸の向き・軸の間を確かめ、2 つを回すジョイントの動きを歯数の比で結ぶ。2 つ目の歯車は、歯が当たらない回す角と理論の軸の間に直す
action-asm-belt-link = 巻き掛けでつなぐ
action-asm-belt-link-tip = 鎖・ベルト・ロープを掛けた車を回すジョイントの動きを、ピッチ円の径の比(鎖車は歯数の比)で結ぶ。向きは同じで、十字掛けは逆
action-asm-mech-link = 機構の動きを結ぶ
action-asm-mech-link-tip = ゼネバ車・がんぎ車・カウントホイール・カム・自在継手の式で、動く側のジョイントを連動元の回る角に結ぶ(止まっては進む動き・従節の上下・不等速の回転)。連動元の側から動かす
action-asm-path-joint = 経路に沿って動かす
action-asm-path-joint-tip = 鎖の環やベルトの印を、巻き掛けの経路に沿って車の回転に合わせて進める(1 つの値で全部の環を動かす)
action-asm-clutch-link = クラッチで入り切りする
action-asm-clutch-link-tip = 出力の軸を入力の軸に同じ速さで連動させ、クラッチの動く側を入れた時だけ回す(切ると止まり、入れるとその位置から続ける)
action-asm-motion-link = モーション リンク
action-asm-motion-link-tip = 2 つのジョイントの動きを比でつなぐ(例: ハンドルが 360 deg 回ると、あごが 10 mm 動く)。タイムラインで後ろのジョイントが前のジョイントに連動し、比と向きは後ろのジョイントの編集で直す
action-asm-motion-study = モーション スタディ
action-asm-motion-study-tip = いくつものジョイントの値を、0〜100 のステップの帯のキーで決めて一緒に動かし、機構の動きを確かめる。形と値は変えない。スタディは文書に残る
action-asm-move-part = 部品を移動
action-asm-move-part-tip = 選んだ部品を中のボディごと値で動かす(位置の機能を足す)。部品を選んで M キーでも始まる
action-asm-new-component = 新しい部品
action-asm-new-component-tip = 選んでいるボディをまとめて部品にする(選んでいなければ空の部品)。ブラウザの部品の木に出て、名前は右クリックの「名前変更」で変える
action-asm-new-constraint = 拘束
action-asm-new-constraint-tip = 部品 1 の面を部品 2 の面に合わせて部品 1 を動かす: 部品 1 の面をクリックし、Ctrl を押しながら部品 2 の面をクリックしてから押す。行(面の組)を足すと全部を同時に満たす
action-asm-new-contact-set = 新しい接触セット
action-asm-new-contact-set-tip = 選んだボディ(2 つ以上)を接触セットにする。接触セットを有効にしている間、ジョイントの部品を引くと、同じセットの相手に食い込む手前で止まる
action-asm-new-rigid-group = 剛性グループ
action-asm-new-rigid-group-tip = 選んでいる部品(2 つ以上)を 1 つの塊にする。どの部品をジョイントや引く操作で動かしても、全部が一緒に動く
action-asm-planetary-link = 遊星の組をつなぐ
action-asm-planetary-link-tip = 遊星歯車の太陽・腕・外輪(と遊星の自転)の回転を、歯数から決まる式でつなぐ。タイムラインでいちばん後ろのジョイントが前の 2 つに連動する。差動は外輪の歯数を太陽と同じにする
action-asm-snap-joint = ジョイント
action-asm-snap-joint-tip = 部品 1 を動かして部品 2 に合わせてつなぐ: 部品 1 の面 → 原点 → 部品 2 の面 → 原点。種類・角度・ずらしは後で変える

## 設計

action-cad-add-datum-axis = 作業軸
action-cad-add-datum-axis-tip = 回転やパターンの軸にする直線を作る。辺を選んで押すと辺に沿う軸、円筒の面で円筒の軸、角 2 つで 2 点を通る軸、平らな面 2 つで交わり
action-cad-add-datum-plane = 作業平面
action-cad-add-datum-plane-tip = スケッチや機能の基準にする平面を作る。面か平面を選んで押すと浮かせた平面、平らな面 2 つで中間平面、角 3 つで 3 点を通る平面
action-cad-add-datum-point = 作業点
action-cad-add-datum-point-tip = 作業平面や作業軸の基準にする点を作る。角を選んで押すと角、円の辺で中心、何も選ばずに押すと座標の点
action-cad-add-sketch = スケッチを作成
action-cad-add-sketch-tip = 空のスケッチを足す。3D のビューで平らな面を選んでいればその面に、なければ押してから XY・YZ・ZX の平面をクリックして選ぶ
action-cad-add-sketch3d = 3D スケッチを追加
action-cad-add-sketch3d-tip = 点と線を 3 次元に置くスケッチを足す。高さの違う図や直交する図を 1 つのスケッチに描き、軸に沿う・平行・直角と 3 次元の角度で形を決める。平らな面を選んでいればその面が基準
action-cad-canvas-calibrate = キャリブレーション
action-cad-canvas-calibrate-tip = 絵の上の長さが分かっている 2 点をクリックし、その本当の長さを打って絵の大きさを合わせる
action-cad-canvas-insert = キャンバス…
action-cad-canvas-insert-tip = 写真や図面の絵を置き、スケッチでなぞる下絵にする。平らな面を選んでいればその面に、ほかは今見ている向きの原点の平面に置く
action-cad-canvas-plane = 平面を選ぶ
action-cad-canvas-plane-tip = キャンバスを置く平面を、原点の XY・YZ・ZX 平面の四角か、ボディの平らな面をクリックして決める
action-cad-chamfer = 面取り
action-cad-chamfer-tip = 押してから辺か面をクリックすると、それに掛けて値を決める欄へ進む(面はそのまわりの辺すべて。いくつも選ぶ時は Ctrl を押しながらクリック)。先に辺や面を選んでいればそれに掛ける
action-cad-draft-plane = 引き出し方向を選ぶ
action-cad-draft-plane-tip = 選んでいる勾配の引き出し方向の平面を、原点の XY・YZ・ZX 平面の四角か作業平面か、ボディの平らな面をクリックして決める
action-cad-extrude = 押し出し
action-cad-extrude-tip = 押してから押し出す領域かボディの平らな面をクリックする(重なった形は分かれた領域ごとに選べる。いくつも選ぶ時は Ctrl を押しながら)。高さをマウスか数字で決めて Enter。高さを決める間にマウスを別の平らな面に載せると、その面まで伸ばし、クリックすると範囲を「対象まで」にして作る。ボディの平らな面を選んでから押すと、その面を押し出す。線だけのスケッチは厚さ 2 mm の壁にして押し出す(薄い押し出し)
action-cad-extrude-regions = 領域を選び直す
action-cad-extrude-regions-tip = 選んでいる押し出しの、押し出す領域をクリックで足す・外す(今の領域を選んだまま始まる)。Enter で決める
action-cad-extrude-to-face = 対象の面までにする
action-cad-extrude-to-face-tip = 選んでいる押し出しの範囲を、クリックした平らな面か頂点か作業平面までにする(斜めの面なら、道具の終わりをその面で切る)。押し出す先がボディの中を通れば切り取りに、通らなければ結合にする
action-cad-fillet = フィレット
action-cad-fillet-tip = 押してから辺か面をクリックすると、それに掛けて値を決める欄へ進む(面はそのまわりの辺すべて。いくつも選ぶ時は Ctrl を押しながらクリック)。先に辺や面を選んでいればそれに掛ける
action-cad-gear = 歯車
action-cad-gear-tip = 押してから、平面 → 中心の順にクリックすると歯車の輪郭とボディができる。種類・モジュール・歯数などは欄で直し、OK か Enter で決める。Esc でやめる
action-cad-gear-outline = 歯車の輪郭
action-cad-gear-outline-tip = 歯車の輪郭だけを置く(ボディは作らない)。レーザーや 2D 輪郭の加工、押し出しにそのまま使える
action-cad-hole-add = 同じ穴を足す
action-cad-hole-add-tip = 選んでいる穴と同じ面に、クリックした位置で同じ穴を足す。Enter で終える
action-cad-hole-on-face = 穴
action-cad-hole-on-face-tip = 押してから、平らな面 → 穴の中心 → 径の順にクリックすると穴ができる。続けて中心をクリックすると同じ穴を足せる。深さ・ザグリや皿・ネジは欄で直し、OK か Enter で決める。Esc でやめる
action-cad-hole-to-face = 穴を止める面を選ぶ
action-cad-hole-to-face-tip = 選んでいる穴の深さを、クリックした平らな面(斜めの面なら底が面に沿う)か頂点までにする
action-cad-import-step = STEP を読み込む…
action-cad-import-step-tip = 他の CAD で作った部品を読み込む。穴やポケットを足し、加工と計測に使える
action-cad-loft = ロフト
action-cad-loft-tip = 押してから断面(別の平面に描いた輪郭)をつなぐ順にクリックし、ガイドレールの線を選ぶ(無ければ Enter)
action-cad-loft-point = 端の点を選び直す
action-cad-measure = 体積を計測
action-cad-measure-tip = 選んでいるボディ(なければ最後のボディ)の体積・表面積・外形
action-cad-mirror-on-face = この面でミラー
action-cad-mirror-on-face-tip = 最後の押し出しなどの形を、この面の反対側に写す
action-cad-mirror-plane = 対称の平面を選ぶ
action-cad-mirror-plane-tip = 選んでいるミラーの対称の平面を、原点の XY・YZ・ZX 平面の四角か作業平面か、ボディの平らな面をクリックして決める
action-cad-move-axis = 回転の軸を選ぶ
action-cad-move-axis-tip = 選んでいる移動/コピーの回転の軸を、原点の X・Y・Z 軸・スケッチの線・ボディの辺(円の辺はその円の軸)をクリックして決める
action-cad-move-from = 元の点を選ぶ
action-cad-move-from-tip = 選んでいる移動/コピーの点から点の動かすボディの上の点を、ボディの角・円の中心・辺の中点・スケッチの点・作業点をクリックして決める。元の形を変えても同じ点を追う
action-cad-move-to = 先の点を選ぶ
action-cad-move-to-tip = 選んでいる移動/コピーの点から点の元の点が来る所を、ボディの角・円の中心・辺の中点・スケッチの点・作業点をクリックして決める。元の形を変えても同じ点を追う
action-cad-move-points = 元の点と先の点を選ぶ
action-cad-move-points-tip = 選んでいる移動/コピーの点から点の元の点と先の点を、ボディの角・円の中心・辺の中点・スケッチの点・作業点をクリックして決める。元の形を変えても同じ点を追う
action-cad-pattern-split-copies = 写しを別のボディに分ける
action-cad-pattern-split-copies-tip = 選んでいるボディのパターン・ミラー(「写しを別のボディにする」を入れた物)の写しを、1 つずつ別のボディにする。個数を増やした後にもう一度使うと、増えた写しも分ける
action-cad-revolve = 回転
action-cad-revolve-tip = 平らな面を先に選ぶか、押してからスケッチの領域をクリック(いくつも選ぶ時は Ctrl を押しながら)、同じ平面の軸をクリックし、角度をマウスか数字で決める(Enter だけなら一周)
action-cad-revolve-axis = 回転軸を選ぶ
action-cad-revolve-axis-tip = 選んでいる回転の軸を、輪郭と同じ平面にある原点の X・Y・Z 軸か、スケッチの線(輪郭のスケッチは補助線も)をクリックして決める
action-cad-revolve-regions = 領域を選び直す
action-cad-revolve-regions-tip = 選んでいる回転の、回す領域をクリックで足す・外す(今の領域を選んだまま始まる)。Enter で決める
action-cad-revolve-to-face = 回転を止める面を選ぶ
action-cad-revolve-to-face-tip = 選んでいる回転の範囲を、クリックした平らな面(回転軸を含む面)までにする
action-cad-sketch-auto-constrain = 自動拘束
action-cad-sketch-auto-constrain-tip = 選んでいるスケッチの、今の位置で既に成り立っている一致・水平・垂直・接するなどと寸法を、足りない分だけ付ける(等しいは推測しない)
action-cad-sketch-export-dxf = DXF として保存…
action-cad-sketch-export-dxf-tip = 選んでいるスケッチの線(補助線を除く)を DXF に書き出す
action-cad-sketch-export-svg = SVG として保存…
action-cad-sketch-export-svg-tip = 選んでいるスケッチの線(補助線を除く)を、1 mm = 1 単位の SVG に書き出す(つながる線は閉じた輪郭にまとめる)
action-cad-sketch-find = スケッチの要素を探す
action-cad-sketch-find-tip = 選んでいるスケッチの点・線・円などを、種類・補助線・拘束の決まり具合・長さ・半径・範囲で絞って表にする
action-cad-sketch-insert-dxf = DXF を挿入…
action-cad-sketch-insert-dxf-tip = DXF の線・円弧・円・点を、選んでいるスケッチへ足す。スケッチを選んでいなければ XY 平面に新しく作る
action-cad-sketch-insert-svg = SVG を挿入…
action-cad-sketch-insert-svg-tip = SVG の線と曲線を、選んでいるスケッチへ足す(曲線は線分と円弧に直す)。スケッチを選んでいなければ XY 平面に新しく作る
action-cad-sketch-redefine-plane = スケッチ平面を再定義
action-cad-sketch-redefine-plane-tip = 選んでいるスケッチを、クリックした面か XY・YZ・ZX の平面へ移す(線と拘束はそのまま)
action-cad-sketch-on-face = 面にスケッチ
action-cad-sketch-on-face-tip = 3D のビューで平らな面を選んでから押す
action-cad-split-plane = 割る平面を選ぶ
action-cad-split-plane-tip = 選んでいるボディの分割の平面を、原点の XY・YZ・ZX 平面の四角か作業平面か、ボディの平らな面をクリックして決める
action-cad-sweep = スイープ
action-cad-sweep-tip = 押してから動かす領域をクリックし、経路にするスケッチの線をクリックする。経路の端の 1 つは輪郭の平面の上に置く
action-cad-text-explode = 文字を線に分解
action-cad-text-explode-tip = 選んでいる文字を、同じ平面の新しいスケッチの線分にする(1 本ずつ動かして直せる)。元の文字は抑制する(消さない)
action-cad-text-font = フォントを変更
action-cad-text-font-tip = 選んでいる文字を PC の輪郭のフォント(TrueType・OpenType)にする。使う字の形を文書に入れるので、フォントの無い PC で開いても形は変わらない
action-cad-text-at-point = スケッチの点に文字
action-cad-text-at-point-tip = スケッチの単独の点を中心に文字を置く。点は拘束で動かせる
action-cad-text-on-face = 面に文字
action-cad-text-on-face-tip = 平らな面を選んでから押すと、面の中心に PC のゴシック体で文字を置く。書体が見つからない時は 1 本線にして知らせる。輪郭は押し出しで彫る・浮かせる
action-cad-text-on-path = スケッチの線に文字
action-cad-text-on-path-tip = スケッチの最初の線(補助線でもよい)に沿って文字を並べる。円なら真上に外向き
action-cad-thread = ねじ
action-cad-thread-tip = 押してから円筒の面(ボスの外側か穴の内側)をクリックすると、面の径に近いねじの呼びとピッチが入る。呼び・長さ・向き・ねじ山は欄で直し、OK か Enter で決める。平らな面のねじ穴は、穴の機能で「ねじ穴のタイプ」をねじ穴にして作る
action-cad-timeline-read-latest-bodies = 前の版の読み方をまとめて外す
action-cad-timeline-read-latest-bodies-tip = 前の版の読み方で、選んだ時点のボディを読んでいる機能の全部に、最新の形を読ませる(1 回で取り消せる)
action-cad-timeline-read-latest-body = 最新の形を読む
action-cad-timeline-read-latest-body-tip = 前の版の読み方で、選んだ時点のボディを読んでいる機能に、後から足した機能の入った形を読ませる(取り消せる)
action-cad-timeline-roll-back = ロールバックの位置
action-cad-timeline-roll-back-tip = タイムラインの印を動かし、その後ろの機能を計算から外す(取り消せる)
action-cad-visibility = 表示/非表示
action-cad-visibility-tip = ボディ・スケッチ・作業平面・部品・まとまり・原点の目を開け閉めする(文書に保存し、取り消せる。形は計算し直さない)

## 加工

action-cam-add-adaptive = 負荷制御粗取り
action-cam-add-adaptive-tip = 底の面(複数可)か閉じた輪郭のスケッチを選んでから押す。工具が材料に掛かる幅を一定に保ち、1 段を深くして速く削る
action-cam-add-chamfer = 面取り
action-cam-add-chamfer-tip = V ビットで縁を斜めに落とす。面を選ぶとその縁、選ばなければいちばん高い面の縁
action-cam-add-circular = ボア・円形
action-cam-add-circular-tip = 上から削れる丸い穴とボスを、壁に沿う円かららせんで削る。穴かボスの壁を選ぶとそれ、選ばなければすべて
action-cam-add-contour = 輪郭
action-cam-add-contour-tip = 面を選ぶとその外周、選ばなければ部品の外形を削る
action-cam-add-drill = 穴あけ
action-cam-add-drill-tip = 最後のセットアップに足す
action-cam-add-engrave = 彫刻
action-cam-add-engrave-tip = スケッチの線を決めた深さでなぞる。スケッチを選ぶとその線、選ばなければ最後のスケッチ
action-cam-add-face = フェイス
action-cam-add-face-tip = 最後のセットアップに足す
action-cam-add-flat3d = 平坦部(3D)
action-cam-add-flat3d-tip = 上を向いた平らな面を見つけて、その高さで仕上げる。面を選ぶとその面だけ
action-cam-add-laser = レーザー
action-cam-add-laser-tip = スケッチの線をレーザーでなぞる・閉じた形の中を埋めて焼く。工具ライブラリにレーザーの工具が要る。スケッチを選ぶとその線、選ばなければ最後のスケッチ
action-cam-add-manual-nc = 手動 NC
action-cam-add-manual-nc-tip = 加工の間で止める(クランプの付け替え・切りくず払い)。加工を選んでいればその後に入れる。止める前に主軸を止めて退避し、再開の後は主軸を回し直して待つ
action-cam-add-morph3d = モーフィング スパイラル(3D)
action-cam-add-morph3d-tip = 加工の範囲の形に沿って縮む 1 本の渦巻きで、なだらかな面を持ち上げずに仕上げる。範囲が無ければ部品の外形(ボールエンドミルがあればそれを使う)
action-cam-add-pattern = 加工のパターン
action-cam-add-pattern-tip = 選んだ加工の経路を、格子・円・鏡写しで写す(1 枚の板から同じ部品を何個も削る)
action-cam-add-pencil = ペンシル(3D)
action-cam-add-pencil-tip = 内側の角や谷を 1 本ずつなぞり、走査線や等高線の削り残しを取る(ボールエンドミルがあればそれを使う)
action-cam-add-pin-holes = ピン穴
action-cam-add-pin-holes-tip = 裏返しの位置合わせのピン穴。表と裏の両方のセットアップに足す
action-cam-add-pocket = ポケット
action-cam-add-pocket-tip = 3D のビューで底の面を選んでから押す(Shift・Ctrl+クリックで複数の面をまとめる)。タイムラインで閉じた輪郭のスケッチを選んでもよい
action-cam-add-project3d = 投影(3D)
action-cam-add-project3d-tip = スケッチの線を真上から部品の面へ落としてなぞる。残し量を負にすると面より下を彫る。スケッチを選ぶとその線、選ばなければ最後のスケッチ(ボールエンドミルがあればそれを使う)
action-cam-add-radial3d = 放射状(3D)
action-cam-add-radial3d-tip = 部品の中心から放射の線をなぞって仕上げる。段分けと往復・一方向を選べる(ボールエンドミルがあればそれを使う)
action-cam-add-ramp3d = ランプ(3D)
action-cam-add-ramp3d-tip = 縦の壁や急な斜面を、1 周 0.5 mm ずつ斜めに下りながら途切れずに仕上げる(ボールエンドミルがあればそれを使う)
action-cam-add-raster3d = 走査線(3D)
action-cam-add-raster3d-tip = 曲面、斜面、面取りを X 方向の往復でなぞる(ボールエンドミルがあればそれを使う)
action-cam-add-rough3d = 3D 粗取り
action-cam-add-rough3d-tip = 3D の部品のまわりを段ごとにオフセットの輪で削り落とす。0.3 mm 残すので、後で仕上げる
action-cam-add-scallop3d = スキャロップ(3D)
action-cam-add-scallop3d-tip = 加工の範囲の縁から、面に沿って一定の間隔で内へずらした輪で仕上げる。急な所でも削り目がそろう。範囲が無ければ部品の外形(ボールエンドミルがあればそれを使う)
action-cam-add-setup = セットアップ
action-cam-add-setup-tip = 最後のボディを加工するセットアップを足す
action-cam-add-slot = スロット
action-cam-add-slot-tip = スケッチの線を溝の中心にして、決めた幅と深さの溝を削る。スケッチを選ぶとその線、選ばなければ最後のスケッチ
action-cam-add-spiral3d = 渦巻き(3D)
action-cam-add-spiral3d-tip = 中心のまわりの渦巻きを外から内へなぞって仕上げる。段分けと削る向きを選べる(ボールエンドミルがあればそれを使う)
action-cam-add-thread = ねじ切り
action-cam-add-thread-tip = ねじ切りミルで、選んだ穴かボスの壁にねじを切る。工具ライブラリにねじ切りミルが要る
action-cam-add-trace = トレース
action-cam-add-trace-tip = 選んだモデルの辺かスケッチの線を、線の高さに沿ってなぞる。辺を選ぶとその辺を V ビットで、選ばなければスケッチの線
action-cam-add-vcarve = V 彫り
action-cam-add-vcarve-tip = スケッチの閉じた輪郭の内側を V ビットで彫る。細い所は浅く尖らせ、太い所は最大の深さまで
action-cam-add-waterline = 等高線(3D)
action-cam-add-waterline-tip = 縦の壁や急な斜面を、0.5 mm ごとの高さで一周ずつ回る(ボールエンドミルがあればそれを使う)
action-cam-defaults-export = 加工の既定を書き出す…
action-cam-defaults-export-tip = 保存した既定を JSON のファイルに書く(別の PC へ持っていく時に)
action-cam-defaults-import = 加工の既定を読み込む…
action-cam-defaults-import-tip = 書き出した既定のファイルを読む。ファイルにある種類だけ置き換える
action-cam-defaults-reset = 加工の既定を初めに戻す
action-cam-defaults-reset-tip = 保存した既定をすべてやめ、どの加工も初めの値で足す
action-cam-export-gcode = G-code を書き出す
action-cam-export-gcode-tip = Carvera Air 向け。文書と同じ場所に書く
action-cam-export-gcode-all = 全セットアップを 1 本に書き出す
action-cam-export-gcode-all-tip = セットアップの間に停止と付け替えを促すコメントを入れて、1 本の G-code にする
action-cam-export-gcode-as = G-code を名前を付けて書き出す…
action-cam-export-gcode-as-tip = 書き出す場所と名前を選ぶ
action-cam-export-gcode-by-tool = 工具の順に並べ替えて書き出す
action-cam-export-gcode-by-tool-tip = 同じ工具の加工をまとめて工具交換を減らす。残り削り・手動 NC・切り抜きの輪郭が前に動く時は並べ替えずに理由を出す
action-cam-export-gcode-selected = この加工だけ G-code に書き出す
action-cam-export-gcode-selected-tip = 選んだ加工だけを書き出す(工具が折れた後に 1 つだけやり直す時など)。CLI・MCP では operations で複数を選べる
action-cam-export-sim-video = 削る様子の動画…
action-cam-export-sim-video-tip = 選んだセットアップを始めから終わりまで削る様子を、今のビューの視点で動画にする(.mp4・.gif・.png は連番)。長さと大きさはレンダリングの「シーンの設定」
action-cam-export-stock = 削った形を STL で書き出す…
action-cam-export-stock-tip = シミュレーションで削った形(再生している時はその時刻の形)を STL にする。格子の粗さの網
action-cam-fixture-add = 固定具を置く
action-cam-fixture-add-tip = クリックで固定具(クランプ)を置く。ネジ穴の近くでは穴に吸い付く。ストックに重なる所では、いちばん近い辺の外へずらす。経路は固定具のまわり 2 mm を避ける
action-cam-holes-ops = 穴から加工を作る
action-cam-holes-ops-tip = 穴の機能の種類・ネジ・径から、もみつけ・下穴・ザグリ・皿の面取りの穴あけをまとめて足す。穴を直すと経路も作り直される。種類を変えた時はもう一度押すと足りない操作を足す
action-cam-setup-sheet = 加工指示書を書き出す
action-cam-setup-sheet-tip = ストックの置き方、原点、工具の順を Markdown で文書の隣に書く
action-cam-setup-sheet-html = 加工指示書(HTML)を書き出す
action-cam-setup-sheet-html-tip = 段取り表に、加工ごとの送り・切り込み・長さと、上から見た経路の図を付けた HTML を文書の隣に書く。ブラウザで開いて印刷できる
action-cam-simulate = シミュレーション
action-cam-simulate-tip = ストックを削ってみて、食い込み・削り残し・シャンクとホルダーの当たりを調べる。下の段の帯で各操作の後の形を見られる
action-cam-simulate-gcode = G-code で確かめる
action-cam-simulate-gcode-tip = 書き出す G-code を読み直して削ってみる(機械に送るものそのもの。ポストの誤りも見つかる)
action-cam-view-gcode = G-code を見る
action-cam-view-gcode-tip = 書き出す前に中身を行番号つきで確かめる。先頭に時間の目安

## ファイル

action-inspect-point-side = 点の内外
action-inspect-point-side-tip = 点が見えているボディの内・外・面の上のどれかと、いちばん近い面とそこでの外向きの向きを表に出す(点は数で指す)

action-io-export-3mf = 3MF を書き出す…
action-io-export-3mf-tip = 見えているボディを 3D プリンタ向けの 3MF にする。ボディごとの色(外観、無ければ材料)と、文書の長さの単位、設計の属性(部品名・作者など)も一緒に書く
action-io-export-step = STEP を書き出す…
action-io-export-step-tip = 最後に残ったボディを STEP にして書き出す
action-io-export-step-each = STEP をボディごとに書き出す…
action-io-export-step-each-tip = 見えているボディを 1 つずつ別の STEP にする。選んだ名前の後ろにボディの名前を付けて並べる
action-io-export-stl = STL を書き出す…
action-io-export-stl-tip = 最後に残ったボディを三角形の網にして書き出す
action-io-export-stl-each = STL をボディごとに書き出す…
action-io-export-stl-each-tip = 見えているボディを 1 つずつ別の STL にする。選んだ名前の後ろにボディの名前を付けて並べる(部品.stl → 部品-ボディ1.stl)
action-io-export-view-dxf = 今のビューを DXF に書き出す…
action-io-export-view-dxf-tip = 今の視点から見えるボディの線(稜線と曲面の輪郭)と表示中のスケッチの線を、1 mm = 1 単位の 2D の DXF にする。透視の視点も平行に投影して書く。隠れ線は書かない
action-io-export-view-dxf-hidden = 今の視点を DXF に書き出す(隠れ線も)…
action-io-export-view-dxf-hidden-tip = 今の視点の DXF に、隠れて見えない線も破線の画層 HIDDEN に分けて書く(見える線は画層 VISIBLE)
action-io-export-view-svg = 今のビューを SVG に書き出す…
action-io-export-view-svg-tip = 今の視点から見えるボディの線と表示中のスケッチの線を、1 mm = 1 単位の SVG にする(LightBurn などのレーザー加工機のソフトで同じ大きさで開ける)。線だけで塗らず、つながる線は閉じた輪郭にまとめる。隠れ線は書かない

## レンダリング

action-render-animation-video = アニメーションの動画…
action-render-animation-video-tip = 段の帯(分解とジョイントの動き)を初めから終わりまで動画にする。視点は今のビューのまま。保存の拡張子で形式を選ぶ(.mp4・.gif・.png は連番)。大きさと 1 秒の枚数は「シーンの設定」
action-render-appearance = 外観
action-render-appearance-tip = ボディ・部品・面に外観(色・金属・粗さ)を付ける窓を開く。ライブラリを分類と名前で探し、このデザイン内の外観の色と粗さを直す
action-render-decal-insert = デカール…
action-render-decal-insert-tip = 選んでいる面に絵(PNG・JPEG・BMP、4 MB まで)を貼る。絵は文書に入れて持つ
action-render-export-gltf = glTF を書き出す…
action-render-export-gltf-tip = 見えているボディを glTF(.glb)にする。外観と材料の色・金属・粗さも書く(単位は m、上は Y)
action-render-light-insert = 光源
action-render-light-insert-tip = 点光源かスポットライトを、ボディの手前の上に置く。位置・照らす点・明るさ(lm)・色は編集パネルで直す
action-render-still = レンダリング…
action-render-still-tip = 今のビューを写真のような静止画(PNG)にする。光線追跡で影と映り込みを描き、ノイズを取る。大きさと画質は「シーンの設定」
action-render-turntable = 回す動画…
action-render-turntable-tip = ボディのまわりを 1 周する動画にする。保存の拡張子で形式を選ぶ(.mp4・.gif・.png は連番)

## 解析

action-study-cancel = 中止
action-study-cancel-tip = 計算をやめる(流れと時間で変わる熱は、ここまでのコマを結果に残す)
action-study-run = 実行
action-study-run-tip = 選んだ研究を解く。研究は自動では解きません。条件や形を変えると結果に「古い」が付きます
action-wave-solve = 音の仕事を解く…
action-wave-solve-tip = 音の仕事の JSON を境界要素法で解き、周波数ごとの表面と受け取る所の音圧を JSON で書き出す

## 機能の右クリックだけに出る操作(タイムライン・ブラウザ・3D のビュー)
## 機能の種類で説明の変わる操作(パラメータを既定として保存・進入位置を置く)は、説明を種類によらない文にした。

action-asm-link-break = リンクを切る
action-asm-link-break-tip = 元のファイルとのつながりをやめ、今の写しのまま持つ(元が変わっても知らせない。取り消せる)
action-asm-link-pin = この版に固定
action-asm-link-pin-tip = 固定すると、元のファイルが変わっても知らせず、最新にもしない
action-asm-link-update = 最新にする
action-asm-link-update-tip = 元のファイルの今の形に差し替える(取り消せる)
action-cad-pattern-axis = 軸を選ぶ
action-cad-pattern-axis-tip = 選んでいるパターンの軸(直線のパターンは向き)を、原点の X・Y・Z 軸・スケッチの線・ボディの辺(円の辺はその円の軸)をクリックして決める
action-cad-pattern-axis2 = 方向 2 を選ぶ
action-cad-pattern-axis2-tip = 選んでいる直線のパターンの方向 2(格子のもう 1 つの向き)を、原点の X・Y・Z 軸・スケッチの線・ボディの辺(円の辺はその円の軸)をクリックして決める
action-cad-pattern-axis-point = 軸の通る点を選ぶ
action-cad-pattern-axis-point-tip = 選んでいる円形パターンの軸の通る点を、ボディの角・円の中心・辺の中点・スケッチの点・作業点をクリックして決める。寸法やパラメータを変えても軸が同じ点に付いて来る
action-cam-contour-chains = 削る輪郭を選ぶ
action-cam-contour-chains-tip = 面の外周と穴の縁、スケッチの線をクリックで足す・外し、Enter で決める。いくつでも選べる。選ばずに Enter なら部品の外形
action-cam-contour-tabs = タブを置く
action-cam-contour-tabs-tip = 経路の上をクリックでタブを足す・外し、Enter で決める。選ばずに Enter なら、タブの数の欄で等間隔に置く
action-cam-defaults-save = パラメータを既定として保存
action-cam-defaults-save-tip = この加工の値(切削条件・残し量・段など)を、次に足す同じ種類の加工の初めの値にする。面・工具・セットアップは保存しない
action-cam-entry-place = 進入位置を置く
action-cam-entry-place-tip = クリックした所から削り始める。らせんなら、そこを中心にらせんで下りる
action-cam-floor-add = 選んだ面を足す
action-cam-floor-add-tip = 3D のビューで選んだ平らな面を、底の面に足す(Shift・Ctrl+クリックで複数選べる)
action-cam-floor-remove = 選んだ面を外す
action-cam-floor-remove-tip = 3D のビューで選んだ面を、底の面から外す
action-cam-rest-pocket = 取残し加工
action-cam-rest-pocket-tip = この工具が届かなかった隅や細い溝だけを、ライブラリの次に先の細い工具で削る(ポケットと輪郭は V・テーパーも)
action-cam-setup-add-body = 削るボディを足す
action-cam-setup-add-body-tip = 1 つのセットアップで、ほかのボディも一緒に削る(1 枚の板から部品を何個も削る時など)
action-cam-setup-origin-pick = 原点を 3D で選ぶ
action-cam-setup-origin-pick-tip = ストックの箱の角・辺の中点・面の中心か、部品の外形の箱の点、部品の角をクリックして、作業座標系の原点にする
action-cam-template-save = テンプレートとして保存…
action-cam-template-save-tip = 選んだ加工(セットアップなら中の加工すべて)を名前を付けて PC に保存し、別のセットアップや文書で使う。面や線は保存せず、使う時に選び直す

## 図面

action-drawing-add-sheet = 用紙を追加
action-drawing-add-sheet-tip = 図面に用紙を追加する
action-drawing-base-view = 基準ビュー
action-drawing-base-view-tip = 形と名前の向きから基準ビューを作る
action-drawing-projected-view = 投影ビュー
action-drawing-projected-view-tip = 親のビューから投影ビューを作る
action-drawing-section-view = 断面ビュー
action-drawing-section-view-tip = 親のビューの切断線から断面ビューを作る
action-drawing-detail-view = 詳細ビュー
action-drawing-detail-view-tip = 親のビューの円の内側を拡大する
action-drawing-move-view = ビューを移動
action-drawing-move-view-tip = 用紙の上の位置か親からの距離を変える
action-drawing-set-view = ビューを編集
action-drawing-set-view-tip = ビューの尺度と隠れ線や接線の表示を変える
action-drawing-delete = 図面を削除
action-drawing-delete-tip = 用紙・ビュー・注記を削除する。子のビューがある時は先に子を削除する
action-drawing-picture = 図面の線を書き出す
action-drawing-picture-tip = 用紙の線と問題を JSON に書き出す
action-cad-surface-patch = 面を張る
action-cad-surface-patch-tip = 閉じた縁をクリックで選び、Enter で厚みの無い面を張る
action-io-export-obj = OBJ を書き出す…
action-io-export-obj-tip = 見えているボディを OBJ にする。ボディの名前・頂点・法線・面を書き、色と材料は書かない
action-cam-nest-create = 板への配置
action-cam-nest-create-tip = 選んだボディを板へ並べるセットアップを作る
action-cam-nest-add-part = 配置する部品を足す
action-cam-nest-add-part-tip = 板への配置に、別のボディを部品として足す
action-cam-nest-remove-part = 配置する部品を外す
action-cam-nest-remove-part-tip = 板への配置から、指定した番号の部品を外す
action-cam-nest-set-part = 配置する部品を直す
action-cam-nest-set-part-tip = 部品の個数、回してよい向き、上に向ける面を直す

action-study-converge = 精度を確かめる
action-study-converge-tip = 3 段の網で解いて結果の落ち着きと誤差の見積もりを確かめる

action-study-check = 点検
action-study-check-tip = 解く前に足りない条件を一覧で示し、直し方を知らせる
action-drawing-set-paper = 用紙を設定
action-drawing-set-paper-tip = 図面の用紙の大きさ・向き・とじ代・ペンと画層の色を決める

action-drawing-set-title = 表題欄を設定
action-drawing-set-title-tip = 表題欄の固定の文字や文書から取る項目と、使う文字の書体を設定する

action-drawing-export-pdf = 図面をPDFに書き出す
action-drawing-export-pdf-tip = 選んだ用紙か全部の用紙を、実寸のページのPDFに書き出す

action-drawing-export-dxf = 図面をDXFに書き出す
action-drawing-export-dxf-tip = 選んだ用紙を、線の役ごとの画層と線種を持つDXFに書き出す

action-drawing-export-svg = 図面をSVGに書き出す
action-drawing-export-svg-tip = 選んだ用紙を、用紙の大きさと線の太さと線種を持つSVGに書き出す
action-cad-import-mesh = STL・3MF を読み込む…
action-cad-import-mesh-tip = STL・3MF の三角形の網を読み込み、表示・計測・加工に使う
action-view-part-hues = 部品ごとに色を変える
action-view-part-hues-tip = 外観や材料の無いボディを、部品ごとの色で見分ける。文書ごとに見え方を覚える
action-cad-sketch-dxf-layers = DXF の画層を一覧
action-cad-sketch-dxf-layers-tip = DXF の画層の名前と形の数を読む。設計は変えない
action-cad-sketch-project-axis = 作業軸を投影
action-cad-sketch-project-axis-tip = 作業軸をスケッチへ投影し、軸を動かすと線や点も付いてくる
action-hrtf-process = HRTF の形式をそろえる
action-hrtf-process-tip = 処理の手順(JSON)で、SOFA の HRTF を読み、サンプリング周波数・方向の格子・立ち上がり・位相をそろえて、SOFA や分けた表に書き出す
action-hrtf-compute = 頭の網から HRTF を計算…
action-hrtf-compute-tip = 頭の網の仕事の JSON を境界要素法で解き、全方向の HRIR を SOFA で書き出す
action-cad-sketch-regions = スケッチの領域を一覧
action-cad-sketch-regions-tip = スケッチの閉じた領域の名前を、押し出しなどで指定できる一覧として読む
action-drawing-dimension = 寸法
action-drawing-dimension-tip = ビューの辺を参照し、形の値を表示する寸法を置く

action-drawing-dimension-set = 寸法をまとめて置く
action-drawing-dimension-set-tip = 選んだ点の列から並列・直列・座標の寸法を一回だけ置く

action-drawing-import-dimensions = モデルの寸法を取り込む
action-drawing-import-dimensions-tip = 選んだスケッチの寸法を、ビューの見える辺を参照する寸法として一回だけ取り込む

action-drawing-note = 注記
action-drawing-note-tip = 用紙に文字か引出線付きの文字を置く

action-drawing-center-mark = 中心の印
action-drawing-center-mark-tip = 円や円弧の中心に十字の印を付ける

action-drawing-center-line = 中心線
action-drawing-center-line-tip = 平行な二本の辺の中間か、円筒の両端の円から中心線を引く

action-drawing-balloon = 番号札
action-drawing-balloon-tip = 部品表の行に対応する番号札を利用者が決めた位置に置く

action-drawing-renumber-balloons = 番号札を振り直す
action-drawing-renumber-balloons-tip = 番号札の番号を現在の部品表の行の順に合わせる

action-drawing-align-balloons = 番号札をそろえる
action-drawing-align-balloons-tip = 選んだ番号札を最初の札と同じ縦か横の位置にそろえる

action-drawing-parts-table = 部品表
action-drawing-parts-table-tip = 選んだ列の部品表を線と文字にして用紙に置く

action-drawing-set-style = 寸法の様式
action-drawing-set-style-tip = 文字・矢印・補助線・桁・単位・公差の様式を用紙ごとに決める
action-cad-thicken = 厚みを付ける
action-cad-thicken-tip = 面のボディに厚みを付けて、閉じたソリッドにする
action-cad-import-iges = IGES を読み込む…
action-cad-import-iges-tip = IGES の面と立体を設計へ挿入する。元のファイルが無くても開けるよう中身を文書に残す
action-params-apply-batch = 式をまとめて適用
action-params-apply-batch-tip = パラメータの表の複数の式を確かめ、すべて通れば1回の変更として適用する

action-study-view-arrows = 矢印を出す
action-study-view-arrows-tip = 一定の間隔の点から、速さと向きを矢印で出す・隠す
action-mech-cam = カム
action-mech-cam-tip = 平面と中心を選び、変位の線図からカムと従節を別のボディで作る
action-mech-belt = 巻き掛け
action-mech-belt-tip = 鎖車・ベルト車・ロープ車に、鎖・ベルト・ロープを掛けた形を作る。最後の 2 つの車に掛けて始め、欄「車」で掛ける車と順を直す
action-mech-belt-split-links = 鎖の環を別のボディに分ける
action-mech-belt-split-links-tip = 選んでいる鎖の巻き掛け(「環ごとのボディ」を入れた物)の 2 つ目からの環を、1 つずつ別のボディにする。環が増えた後にもう一度使うと、増えた環も分ける
action-mech-universal-joint = 自在継手
action-mech-universal-joint-tip = 平面と入力の軸の点を選び、角度のついた 2 本の軸をつなぐ自在継手を 3 つのボディで作る
action-cad-wrap = 巻き付け
action-cad-wrap-tip = スケッチや文字の輪郭を円柱の外側か筒の内側の壁に巻き付けて、浮き彫り・彫り込みにする
