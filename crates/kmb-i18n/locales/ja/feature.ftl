### 欄で足す機能の名前と説明(ツールバー)
### ID は機能の種類の版(@1)を外し、「.」と「_」を「-」にして頭に feature- を付けた物。説明は後ろに -tip。
### 日本語はモジュールが付けた名前と同じにする(kmb-ui の試験が比べる)。

feature-solid-hole = 穴
feature-solid-hole-tip = スケッチの単独の点(線や円に使っていない点)すべてに穴をあける
feature-solid-thread = ねじ
feature-solid-thread-tip = 円筒の面にメートル・ユニファイ・管用平行ねじを付ける。属性のみか、ねじ山の形を作るかを選べる
feature-solid-shell = シェル
feature-solid-shell-tip = 立体をくり抜いて殻にする。選んだ面は取り除いて開け、ボディを選ぶと中を空洞にする
feature-solid-boolean = ブーリアン
feature-solid-boolean-tip = 対象のボディに、道具のボディを結合、切り取り、交差する(道具はいくつでも)
feature-solid-split = ボディを分割
feature-solid-split-tip = ボディを平面で 2 つに割る(表と裏を別の段取りで削る時など)。法線の側が元のボディの名前を受け継ぎ、反対の側は新しいボディになる
feature-solid-move = 移動/コピー
feature-solid-move-tip = ボディを値で動かす・回す(コピーを入れると元を残して写す)。値を打つまで動かない
feature-solid-delete-faces = 面を削除
feature-solid-delete-faces-tip = 選んだ面を消し、まわりの面を延ばしてふさぐ(フィレットの丸めや面取りの面を消すと角に戻る)
feature-solid-draft = 勾配
feature-solid-draft-tip = 選んだ平らな面を、引き出し方向の平面との交わりを軸に傾ける(型から抜くための勾配)。まわりの面は延びるか縮む
feature-solid-offset-faces = 面をオフセット
feature-solid-offset-faces-tip = 選んだ面を法線の向きへ動かす。正で肉を足し、負で削る(曲がった面にも使える。穴の壁を負にすると穴が広がる)
feature-solid-replace-face = 面を置換
feature-solid-replace-face-tip = 選んだ平らな面(ソース面)を、ターゲット面の平面に置き換える。まわりの面は延びるか縮む
feature-solid-scale = 尺度
feature-solid-scale-tip = ボディの大きさを、基準の点を中心に倍率で変える(不均一なら X・Y・Z を別々に)
feature-cad-gear = 歯車の輪郭
feature-cad-gear-tip = 平面の上に歯車の輪郭を置く。モジュールと歯数から歯の形を作り、押し出し・2D 輪郭の加工・レーザーにそのまま使える
feature-cad-gear-body = 歯車のボディ
feature-cad-gear-body-tip = 歯車の輪郭を歯の幅だけ押し出すかねじって立体にする。やまばは中央で左右の歯すじを合わせる
feature-cad-gear-piece = 歯車の部品
feature-cad-gear-piece-tip = 割り歯車のもう片方の半分か、植え歯の 1 枚の歯。寸法は元の歯車のボディで直す
feature-cad-datum-axis = 作業軸
feature-cad-datum-axis-tip = 回転やパターンの軸にする直線を作る(2 点を通る、辺に沿う、円筒の軸、2 平面の交わり)
feature-cad-datum-plane = 作業平面
feature-cad-datum-plane-tip = スケッチや機能の基準にする平面を作る(面・平面から浮かせる、軸のまわりに傾ける、2 つの面の真ん中、3 点を通る)
feature-cad-datum-point = 作業点
feature-cad-datum-point-tip = 作業平面や作業軸の基準にする点を作る(ボディの角、円の辺の中心、座標)
feature-solid-mirror = ミラー
feature-solid-mirror-tip = 機能の形を、平面の反対側に写して作る(新しいボディの機能なら結合、切り取りなら切り取り)
feature-solid-linear-pattern = 矩形状パターン
feature-solid-linear-pattern-tip = 機能の形を一定の間隔で並べる
feature-solid-circular-pattern = 円形状パターン
feature-solid-circular-pattern-tip = 機能の形を軸まわりに並べる
feature-fea-static = 静的応力
feature-fea-static-tip = 固定する面と荷重を付けて、応力・変位・安全率を色で見る(線形・小変形の目安)
feature-fea-thermal = 熱
feature-fea-thermal-tip = 温度を決める面・熱が入る面・空気へ逃げる面を付けて、定常や時間で変わる温度の分布を色で見る
feature-fea-modal = 固有振動
feature-fea-modal-tip = 固定する面を付けて、揺れやすい周波数(共振)と揺れの形を見る。主軸の回転(約 170〜400 Hz)と比べる
feature-fea-topology = 軽い形の参考
feature-fea-topology-tip = 固定と荷重から、力を伝えるのに要る所だけ残した形を参考に見る(形は変えない。見て肉抜きを描く)
feature-flow-wing = 翼の揚力
feature-flow-wing-tip = 翼のボディ(主翼・尾翼)の揚力・誘導抗力・中立点を渦格子法で出す(上は +Z)
feature-flow-section = 2D の流れ
feature-flow-section-tip = ボディを断面で切り、まわりの流れ(速さ・圧力・渦)と抗力を見る(格子ボルツマン法)
feature-flow-volume = 3D の流れ
feature-flow-volume-tip = ボディのまわりの 3 次元の流れと抗力を解き、表面の圧力と流線、断面の速さ・圧力・渦を見る(1 分ほどかかる)
feature-wave-radiate = 音の放射・散乱
feature-wave-radiate-tip = 振動する面から外へ出る音と、平面波・点音源の音がボディに当たって散る音を周波数ごとに解き、表面と断面の音圧と指向性を見る(境界要素法)
feature-hrtf-compute = 頭の HRTF
feature-hrtf-compute-tip = 頭のボディと左右の耳の入口から、全方向の頭部伝達関数(HRTF)を境界要素法で計算し、方向ごとの左右の大きさと両耳の差を見る
feature-solid-surface-patch = 面を張る
feature-solid-surface-patch-tip = 閉じた縁に厚みの無い面を張る
feature-cam-setup = セットアップ
feature-cam-setup-tip = 削る部品、ストック、原点、安全高さを決める

feature-solid-import-mesh = 網の読み込み
feature-solid-import-mesh-tip = STL・3MF の三角形の網を読み込み、表示・計測・加工に使う
feature-asm-position = 位置
feature-asm-position-tip = 部品の中心で X・Y・Z の順に回してから、世界座標の距離だけ動かす。一緒に動くジョイントの部品も付いて来る
feature-asm-closing-joint = 輪を閉じるジョイント
feature-asm-closing-joint-tip = 輪になってつながる部品(四節リンク・スライダクランクなど)の、輪の最後のつなぎ。輪の中で値を決めていないジョイントの値を、輪が閉じるように決める
feature-asm-path-joint = 経路のジョイント
feature-asm-path-joint-tip = 鎖の環やベルトの印のボディを、巻き掛けの経路に沿って動かす。値は経路の上の距離
feature-cam-spiral3d = 渦巻き(3D)
feature-cam-spiral3d-tip = 中心のまわりの渦巻きを外から内へなぞって仕上げる。段分けと削る向きを選べる
feature-cam-radial3d = 放射状(3D)
feature-cam-radial3d-tip = 中心から放射の線をなぞって仕上げる。段分けと往復・一方向を選べる
feature-solid-thicken = 厚みを付ける
feature-solid-thicken-tip = 面のボディに厚みを付けて、閉じたソリッドにする
feature-solid-import-iges = IGES の読み込み
feature-solid-import-iges-tip = IGES の面と立体を読み込む。閉じない面は面のボディとして残し、読めない面の理由を知らせる

feature-tool-clearance-warning = 工具が届かない所が { $count } か所あります。入る工具径の目安は { $diameter } mm 以下です。小さい工具で取残し加工をしてください
feature-boolean-unreached-warning = 切り取り・結合が対象のボディに届いていないので、形は変わりません。位置か大きさを見直してください
# $names: 道具のボディの名前を「・」でつないだ物
feature-boolean-tools-unreached-warning = 道具のボディ「{ $names }」は、対象のボディに届いていません。位置か大きさを見直してください
# $total: 押し出した形の数、$missed: そのうち届いていない数
feature-extrude-some-unreached-warning = 押し出した { $total } 個の形のうち { $missed } 個が、対象のボディに届いていません。位置か大きさを見直してください
# $total: 回した形の数、$missed: そのうち届いていない数
feature-revolve-some-unreached-warning = 回した { $total } 個の形のうち { $missed } 個が、対象のボディに届いていません。位置か大きさを見直してください
feature-face-came-apart-warning = 面を動かすと、形が離れた塊に分かれます(面の上に載った形の足元が無くなっていないか確かめてください)
feature-shell-came-apart-warning = 面を開けると、形が離れた塊に分かれます(止まり穴のまわりの壁などが浮いていないか確かめてください)

feature-mech-cam = カム
feature-mech-cam-tip = 変位の線図からカムと従節の輪郭を作り、別のボディへ押し出す
feature-mech-cam-follower = カムの従節
feature-mech-cam-follower-tip = カムの従節の輪郭を別のボディへ押し出す
feature-mech-clutch = クラッチ
feature-mech-clutch-tip = 軸の上に、固定の側と軸の向きに動く側のクラッチを別のボディで作る。動く側は切りの位置に置く
feature-mech-clutch-moving = クラッチの動く側
feature-mech-clutch-moving-tip = クラッチの軸の向きに動く側を別のボディで作る
feature-mech-belt = 巻き掛け
feature-mech-belt-tip = 鎖車・ベルト車・ロープ車に、鎖・ベルト・ロープを掛けた形を作る。掛ける順に車のボディを選ぶ
feature-mech-belt-link = 鎖の環
feature-mech-belt-link-tip = 環ごとのボディにした鎖の、2 つ目からの環のボディ
feature-mech-universal-joint = 自在継手
feature-mech-universal-joint-tip = 角度のついた 2 本の軸を十字のピンでつなぐ。入力のヨーク・十字・出力のヨークを別のボディで作る
feature-mech-universal-joint-part = 自在継手の部品
feature-mech-universal-joint-part-tip = 自在継手の十字か出力のヨークを別のボディで作る
feature-cad-wrap = 巻き付け
feature-cad-wrap-tip = スケッチや文字の輪郭を円柱の外側か筒の内側の壁に巻き付けて、浮き彫り・彫り込みにする

# スケッチで、線が点ほどに潰れる寸法・拘束と誤った選び方を付ける前に断る理由
feature-sketch-refuse-collapse = { $kind ->
    [line] 線
    [circle] 円
    [arc] 円弧
    [ellipse] 楕円
   *[other] 曲線
} { $entity } が点になるので付けません
feature-sketch-refuse-far = 点 { $entity } が遠くへ飛ぶので付けません
feature-sketch-refuse-same = 同じ{ $kind ->
    [line] 線
    [circle] 円
    [arc] 円弧
    [ellipse] 楕円
    [point] 点
   *[other] 曲線
} { $entity } を 2 つ選んでいるので付けません
feature-sketch-refuse-arc-length = 弧長 { $value } は 0 より大きい値ではないので付けません
feature-sketch-refuse-own-end = 点 { $point } は線 { $line } 自身の端なので付けません
feature-sketch-refuse-short-slot = 長穴の全長が幅より短くなるので付けません
feature-sketch-refuse-fold = 線 { $entity } が裏返る大きさなので付けません
