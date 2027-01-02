### Names and descriptions of features added with fields (toolbar)
### The ID is the feature type without its version (@1), with "." and "_" turned into "-", prefixed by feature-. Descriptions add -tip.

feature-solid-hole = Hole
feature-solid-hole-tip = Drill a hole at every lone sketch point (points not used by lines or circles)
feature-solid-thread = Thread
feature-solid-thread-tip = Add a metric, unified or parallel pipe thread to a cylindrical face. Choose cosmetic attributes or modeled thread geometry
feature-solid-shell = Shell
feature-solid-shell-tip = Hollow out a solid into a shell. Selected faces are removed to open it; selecting a body makes a closed cavity inside
feature-solid-boolean = Combine
feature-solid-boolean-tip = Join, cut or intersect tool bodies with the target body (any number of tools)
feature-solid-split = Split Body
feature-solid-split-tip = Split a body in two with a plane (to cut the top and bottom in separate setups, for example). The side the normal points to keeps the original body's name; the other side becomes a new body
feature-solid-move = Move/Copy
feature-solid-move-tip = Move or rotate bodies by value (with Copy on, the original is kept). Nothing moves until a value is entered
feature-solid-delete-faces = Delete Faces
feature-solid-delete-faces-tip = Delete the selected faces and extend the surrounding faces to close the gap (deleting fillet or chamfer faces brings back the corner)
feature-solid-draft = Draft
feature-solid-draft-tip = Tilt the selected flat faces about their intersection with the pull-direction plane (a draft for releasing from a mold). Surrounding faces extend or shrink
feature-solid-offset-faces = Offset Faces
feature-solid-offset-faces-tip = Move the selected faces along their normals. Positive adds material, negative removes it (works on curved faces too; a negative value on a hole wall widens the hole)
feature-solid-replace-face = Replace Face
feature-solid-replace-face-tip = Replace the selected flat faces (source faces) with the plane of the target face. Surrounding faces extend or shrink
feature-solid-scale = Scale
feature-solid-scale-tip = Resize bodies by a factor about a base point (non-uniform scales X, Y and Z separately)
feature-cad-gear = Gear Profile
feature-cad-gear-tip = Place a gear profile on a plane. The tooth shape comes from the module and number of teeth, and the profile can be extruded, contour machined or laser cut as is
feature-cad-gear-body = Gear Body
feature-cad-gear-body-tip = Extrude or twist a gear profile by its face width. Herringbone teeth meet with opposite helix hands at the center
feature-cad-gear-piece = Gear Piece
feature-cad-gear-piece-tip = The other half of a split gear, or one inserted tooth. Change the sizes in the original gear body
feature-cad-datum-axis = Construction Axis
feature-cad-datum-axis-tip = Create a straight line to use as an axis for revolves and patterns (through two points, along an edge, a cylinder's axis, or where two planes meet)
feature-cad-datum-plane = Construction Plane
feature-cad-datum-plane-tip = Create a plane to use as a reference for sketches and features (offset from a face or plane, tilted about an axis, midway between two faces, or through three points)
feature-cad-datum-point = Construction Point
feature-cad-datum-point-tip = Create a point to use as a reference for construction planes and axes (a body corner, the center of a circular edge, or coordinates)
feature-solid-mirror = Mirror
feature-solid-mirror-tip = Copy a feature's shape to the other side of a plane (joined for a new-body feature, cut for a cut)
feature-solid-linear-pattern = Rectangular Pattern
feature-solid-linear-pattern-tip = Repeat a feature's shape at a constant spacing
feature-solid-circular-pattern = Circular Pattern
feature-solid-circular-pattern-tip = Repeat a feature's shape around an axis
feature-fea-static = Static Stress
feature-fea-static-tip = Add fixed faces and loads to see stress, displacement and safety factor in color (a linear, small-deformation estimate)
feature-fea-thermal = Thermal
feature-fea-thermal-tip = Add faces with set temperatures, faces where heat comes in and faces losing heat to the air to see steady-state or time-varying temperature distributions in color
feature-fea-modal = Modal Frequencies
feature-fea-modal-tip = Add fixed faces to see the frequencies it vibrates at easily (resonance) and the mode shapes. Compare them with the spindle speed (about 170–400 Hz)
feature-fea-topology = Lightweight Shape Guide
feature-fea-topology-tip = From fixtures and loads, see a reference shape that keeps only what is needed to carry the forces (the shape is unchanged; look at it and sketch the pockets yourself)
feature-flow-wing = Wing Lift
feature-flow-wing-tip = Find lift, induced drag and neutral point of wing bodies (main wing, tail) with the vortex lattice method (up is +Z)
feature-flow-section = 2D Flow
feature-flow-section-tip = Cut a body with a section to see the surrounding flow (speed, pressure, vorticity) and drag (lattice Boltzmann method)
feature-flow-volume = 3D Flow
feature-flow-volume-tip = Solve the 3D flow and drag around a body to see surface pressure and streamlines, and speed, pressure and vorticity on a section (takes about a minute)
feature-wave-radiate = Sound Radiation and Scattering
feature-wave-radiate-tip = Solve, frequency by frequency, the sound radiated by vibrating faces and the sound scattered when a plane wave or a point source hits the bodies, and view the pressure on the surface and a section, and the directivity (boundary element method)
feature-hrtf-compute = Head HRTF
feature-hrtf-compute-tip = Compute head-related transfer functions (HRTF) in all directions from a head body and the left and right ear entrances with the boundary element method, and view the left and right levels and the interaural differences by direction
feature-solid-surface-patch = Surface patch
feature-solid-surface-patch-tip = Create a sheet body spanning a closed boundary
feature-cam-setup = Setup
feature-cam-setup-tip = Set the parts, stock, origin, and safe heights for machining

feature-solid-import-mesh = Mesh import
feature-solid-import-mesh-tip = Import a triangle mesh from STL or 3MF for viewing, measuring, and machining
feature-asm-position = Position
feature-asm-position-tip = Rotate the component about its center in X, Y, Z order, then translate along world axes. Parts connected to follow it move together.
feature-asm-closing-joint = Closing joint
feature-asm-closing-joint-tip = The last connection of parts that join in a loop (four-bar linkage, slider-crank, and so on). Sets the values of the loop joints that are not driven so that the loop closes.
feature-asm-path-joint = Path Joint
feature-asm-path-joint-tip = Move chain-link or belt-mark bodies along a wrap path. The value is the distance along the path
feature-cam-spiral3d = Spiral (3D)
feature-cam-spiral3d-tip = Finish by tracing a spiral from outside in around the center. Choose depth levels and cutting direction
feature-cam-radial3d = Radial (3D)
feature-cam-radial3d-tip = Finish by tracing radial lines from the center. Choose depth levels and back-and-forth or one-way cutting
feature-solid-thicken = Thicken
feature-solid-thicken-tip = Add thickness to a sheet body to create a closed solid
feature-solid-import-iges = IGES import
feature-solid-import-iges-tip = Read IGES surfaces and solids, retaining open sheets and reporting faces that cannot be read.

feature-tool-clearance-warning = The tool cannot reach { $count } regions. An estimated fitting tool diameter is { $diameter } mm or less. Use a smaller tool for rest machining.
feature-boolean-unreached-warning = The cut or join does not reach the target body, so the shape does not change. Check the position or size.
# $names: names of the tool bodies, joined with "・"
feature-boolean-tools-unreached-warning = These tool bodies do not reach the target body: { $names }. Check their position or size.
# $total: number of extruded shapes, $missed: how many of them miss the target
feature-extrude-some-unreached-warning = Of the { $total } extruded shapes, the number that do not reach the target body is { $missed }. Check their position or size.
# $total: number of revolved shapes, $missed: how many of them miss the target
feature-revolve-some-unreached-warning = Of the { $total } revolved shapes, the number that do not reach the target body is { $missed }. Check their position or size.
feature-face-came-apart-warning = Moving the face leaves the shape in separate pieces. Check that whatever stands on the face still has its base.
feature-shell-came-apart-warning = Opening the face leaves the shape in separate pieces. Check that the wall around a blind hole, for example, is not left loose.

feature-mech-cam = Cam
feature-mech-cam-tip = Build cam and follower profiles from a displacement diagram and extrude them as separate bodies
feature-mech-cam-follower = Cam Follower
feature-mech-cam-follower-tip = Extrude a cam follower profile as a separate body
feature-mech-clutch = Clutch
feature-mech-clutch-tip = Build a clutch on an axis with a fixed side and a side that slides along the axis as separate bodies. The sliding side is placed disengaged
feature-mech-clutch-moving = Clutch Sliding Side
feature-mech-clutch-moving-tip = Build the side of a clutch that slides along the axis as a separate body
feature-mech-belt = Belt and Chain Wrap
feature-mech-belt-tip = Wrap a chain, belt, or rope around sprockets, pulleys, or rope sheaves. Select the wheel bodies in wrapping order
feature-mech-belt-link = Chain Link
feature-mech-belt-link-tip = Body of one link, from the second link on, of a chain split into link bodies
feature-mech-universal-joint = Universal Joint
feature-mech-universal-joint-tip = Link two angled shafts with a cross of pins. Creates the input yoke, cross and output yoke as separate bodies
feature-mech-universal-joint-part = Universal Joint Part
feature-mech-universal-joint-part-tip = Create the cross or output yoke of a universal joint as a separate body
feature-cad-wrap = Wrap
feature-cad-wrap-tip = Wrap a sketch or text profile around the outside of a rod or the inner wall of a tube to emboss or engrave it

# Reasons for refusing sketch dimensions and constraints that would collapse a curve, or an invalid selection
feature-sketch-refuse-collapse = Not added: { $kind ->
    [line] line
    [circle] circle
    [arc] arc
    [ellipse] ellipse
   *[other] curve
} { $entity } would collapse to a point
feature-sketch-refuse-far = Not added: point { $entity } would be thrown far away
feature-sketch-refuse-same = Not added: the same { $kind ->
    [line] line
    [circle] circle
    [arc] arc
    [ellipse] ellipse
    [point] point
   *[other] curve
} { $entity } is selected twice
feature-sketch-refuse-arc-length = Not added: arc length { $value } is not greater than 0
feature-sketch-refuse-own-end = Not added: point { $point } is an end of line { $line } itself
feature-sketch-refuse-short-slot = Not added: the slot would be shorter than its width
feature-sketch-refuse-fold = Not added: line { $entity } would fold back
