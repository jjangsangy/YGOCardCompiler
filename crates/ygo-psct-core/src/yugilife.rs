//! Procedural Yu-Gi-Oh! Series 10 Card Frame & Asset Generator based on `alixsep/yugilife`.
//!
//! Implements:
//! - The 3D RGB polynomial color-grading engine (`apply_yugilife_polynomial_rgb`) and exact
//!   Series 10 `chromapair` preset coefficients from `alixsep/yugilife` (`packages/yugilife-core/src/color-grading.ts`
//!   and `packages/yugilife-templates/templates/card/series-10/color-presets.json`).
//! - The trapezoid bevel layer renderer (`drawBevel` from `packages/yugilife-core/src/rendering/default-renderers.ts`)
//!   for `outerBevel` (`28,28,757,1128`, thickness `3`) and `titleBevel` (`45,47.5,724,91`, thickness `7.5`).
//! - Self-contained procedural SVG `data:image/svg+xml;utf8,...` generators for all 12 card frame variants
//!   (Normal, Effect, Ritual, Fusion, Synchro, Xyz, Pendulum Normal, Pendulum Effect, Link, Token, Spell, Trap),
//!   9 Attribute/Spell/Trap orbs, 9 Spell/Trap bracket headers, 6 Spell/Trap property icons,
//!   2 Level/Rank star spheres, and 8 Link arrow sprites — requiring zero copyrighted static bitmaps on disk.

#[cfg(not(target_arch = "wasm32"))]
use crate::yugilife_s10_data::*;
use std::sync::OnceLock;

/// Canonical 3D RGB polynomial basis exponents `[[r_exp, g_exp, b_exp]; 20]` from
/// `alixsep/yugilife/packages/yugilife-core/src/color-grading.ts`.
pub const CANONICAL_EXPONENTS: [[u8; 3]; 20] = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
    [2, 0, 0],
    [1, 1, 0],
    [1, 0, 1],
    [0, 2, 0],
    [0, 1, 1],
    [0, 0, 2],
    [3, 0, 0],
    [2, 1, 0],
    [2, 0, 1],
    [1, 2, 0],
    [1, 1, 1],
    [1, 0, 2],
    [0, 3, 0],
    [0, 2, 1],
    [0, 1, 2],
    [0, 0, 3],
];

/// Series 10 polynomial color preset identifiers from `alixsep/yugilife`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum YugilifePresetName {
    EffectFrameIdentityS10,
    NormalFrameS10,
    RitualFrameS10,
    FusionFrameS10,
    SynchroFrameS10,
    TokenFrameS10,
    SpellFrameS10,
    TrapFrameS10,
    EffectBoxS10,
    NormalEffectBoxS10,
    RitualEffectBoxS10,
    FusionEffectBoxS10,
    SynchroEffectBoxS10,
    LinkEffectBoxS10,
    TokenEffectBoxS10,
    SpellEffectBoxS10,
    TrapEffectBoxS10,
}

impl YugilifePresetName {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EffectFrameIdentityS10 => "effect-frame-s10",
            Self::NormalFrameS10 => "normal-frame-s10",
            Self::RitualFrameS10 => "ritual-frame-s10",
            Self::FusionFrameS10 => "fusion-frame-s10",
            Self::SynchroFrameS10 => "synchro-frame-s10",
            Self::TokenFrameS10 => "token-frame-s10",
            Self::SpellFrameS10 => "spell-frame-s10",
            Self::TrapFrameS10 => "trap-frame-s10",
            Self::EffectBoxS10 => "effect-box-s10",
            Self::NormalEffectBoxS10 => "normal-effect-box-s10",
            Self::RitualEffectBoxS10 => "ritual-effect-box-s10",
            Self::FusionEffectBoxS10 => "fusion-effect-box-s10",
            Self::SynchroEffectBoxS10 => "synchro-effect-box-s10",
            Self::LinkEffectBoxS10 => "link-effect-box-s10",
            Self::TokenEffectBoxS10 => "token-effect-box-s10",
            Self::SpellEffectBoxS10 => "spell-effect-box-s10",
            Self::TrapEffectBoxS10 => "trap-effect-box-s10",
        }
    }

    pub const fn coefficients(self) -> &'static [[f64; 3]] {
        match self {
            Self::EffectFrameIdentityS10 => &IDENTITY_COEFFS,
            Self::NormalFrameS10 => &NORMAL_FRAME_S10_COEFFS,
            Self::RitualFrameS10 => &RITUAL_FRAME_S10_COEFFS,
            Self::FusionFrameS10 => &FUSION_FRAME_S10_COEFFS,
            Self::SynchroFrameS10 => &SYNCHRO_FRAME_S10_COEFFS,
            Self::TokenFrameS10 => &TOKEN_FRAME_S10_COEFFS,
            Self::SpellFrameS10 => &SPELL_FRAME_S10_COEFFS,
            Self::TrapFrameS10 => &TRAP_FRAME_S10_COEFFS,
            Self::EffectBoxS10 => &EFFECT_BOX_S10_COEFFS,
            Self::NormalEffectBoxS10 => &NORMAL_EFFECT_BOX_S10_COEFFS,
            Self::RitualEffectBoxS10 => &RITUAL_EFFECT_BOX_S10_COEFFS,
            Self::FusionEffectBoxS10 => &FUSION_EFFECT_BOX_S10_COEFFS,
            Self::SynchroEffectBoxS10 => &SYNCHRO_EFFECT_BOX_S10_COEFFS,
            Self::LinkEffectBoxS10 => &LINK_EFFECT_BOX_S10_COEFFS,
            Self::TokenEffectBoxS10 => &TOKEN_EFFECT_BOX_S10_COEFFS,
            Self::SpellEffectBoxS10 => &SPELL_EFFECT_BOX_S10_COEFFS,
            Self::TrapEffectBoxS10 => &TRAP_EFFECT_BOX_S10_COEFFS,
        }
    }
}

const IDENTITY_COEFFS: [[f64; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
];

const FUSION_FRAME_S10_COEFFS: [[f64; 3]; 4] = [
    [0.261281195161, -0.252552181119, 0.26755251125],
    [0.003775588766, 0.434956717386, 0.228384018506],
    [0.890389517092, 0.342804459364, 0.388893983248],
    [-0.298697981299, 0.372869634613, 0.027372194457],
];

const TOKEN_FRAME_S10_COEFFS: [[f64; 3]; 4] = [
    [-0.085724915675, 0.241241242992, 0.25380687568],
    [0.577451610073, 0.086671998068, 0.165656184405],
    [0.04371546157, 0.141496175896, -0.131217969631],
    [0.319333558707, 0.375354787525, 0.62523158148],
];

const RITUAL_FRAME_S10_COEFFS: [[f64; 3]; 10] = [
    [-0.042415943501, 0.330351505289, 0.619447254463],
    [0.079729619989, -0.000542025525, 0.003878571731],
    [0.644304471387, 0.352101695381, 0.176023334845],
    [0.448622429163, -0.026681708702, 0.056861482802],
    [0.030790416865, 0.000889285165, 0.007396508577],
    [0.178222025705, 0.200786847083, 0.09713321223],
    [0.178108417631, 0.055833170285, 0.068789884003],
    [-0.829351673679, -0.430338925766, -0.257105048668],
    [-0.326105246033, -0.089567789159, -0.074600397443],
    [0.338445525208, 0.432352637186, 0.191176321893],
];

const NORMAL_FRAME_S10_COEFFS: [[f64; 3]; 20] = [
    [0.626700715667, 0.35650568548, 0.037025560614],
    [0.004576402189, -0.12417718962, -0.15386573554],
    [0.29562219971, 0.693207387603, 0.660551438368],
    [0.120398822669, -0.10972670332, -0.028238666135],
    [-0.005584415356, -0.113642185295, -0.148153177347],
    [0.156358432777, 0.53120640568, 0.53787404599],
    [0.040275367377, 0.078709694336, 0.176428851947],
    [-0.125808733442, -0.401334011969, -0.316867434621],
    [-0.163502525491, -0.391235575005, -0.290326767593],
    [0.003170983496, 0.006516089074, 0.036700055395],
    [-0.019983139899, -0.042396091364, -0.069938603547],
    [0.065544969518, 0.460002426548, 0.491450900103],
    [-0.003495028114, 0.223109203589, 0.323885678021],
    [-0.134763957763, -0.167877345368, -0.084885655253],
    [-0.124509633797, -0.091046348213, -0.007088190253],
    [0.035572524136, 0.227714161498, 0.245519802481],
    [-0.238573501738, -0.551562441876, -0.530152539069],
    [-0.07823345324, -0.14092492895, -0.176676043987],
    [0.163031781939, 0.293059456341, 0.169583119269],
    [0.399652551908, 0.619901428314, 0.411284406075],
];

const SYNCHRO_FRAME_S10_COEFFS: [[f64; 3]; 20] = [
    [0.665543215874, 0.654931394167, 0.525929447442],
    [0.134193368231, 0.169523968761, 0.241350299133],
    [-0.053758989998, -0.372274986288, -0.42125405266],
    [0.910493739388, 1.016541509404, 1.122292575977],
    [0.061348448745, 0.111754926604, 0.199720868882],
    [-0.242721662481, -0.403963087947, -0.447389291998],
    [0.276038905285, 0.325879589172, 0.340148963914],
    [0.610670371092, 0.874025776948, 0.963998774384],
    [0.400741086032, 0.584769702905, 0.570385868755],
    [-0.207443911855, -0.280075618087, -0.364994339229],
    [-0.093967735872, -0.045666366755, 0.029685501746],
    [-0.425499949062, -0.510908765707, -0.563101101387],
    [-0.165746732011, -0.173285509984, -0.219570357464],
    [0.115808041678, 0.296798579068, 0.320840258308],
    [-0.091830603805, -0.03261015566, -0.093082504168],
    [-0.530488622931, -0.690770986096, -0.791268007865],
    [0.308231344139, 0.595343298783, 0.666275316321],
    [-0.212492693893, -0.194526889112, -0.213209341606],
    [-0.684040004418, -0.915418616447, -0.93997869317],
    [-0.982011554514, -1.388984271029, -1.363432662526],
];

const SPELL_FRAME_S10_COEFFS: [[f64; 3]; 20] = [
    [0.798496362048, 0.299449710259, 0.158180300075],
    [0.498389085728, 0.186488478006, 0.271030653231],
    [-3.291222705705, -0.030270607244, 0.112951877762],
    [-2.086456156338, 0.605423570371, 0.631525947838],
    [0.469153478888, 0.158515393648, 0.21963784359],
    [-2.16528419485, -0.195730168236, -0.209161928644],
    [-1.420937299085, 0.110019493017, -0.051920753039],
    [2.999768409207, 0.242502771195, 0.511367358527],
    [4.148627713891, 0.023142391605, 0.152185285182],
    [1.848252560554, -0.167193082162, -0.218848370055],
    [0.212358307776, 0.03980724842, 0.033825669558],
    [-1.565829495077, -0.342641336491, -0.476577772207],
    [-1.19556011676, -0.207792354846, -0.490773415049],
    [2.154472112203, -0.064673733764, 0.000512435453],
    [2.407324613283, -0.20580147345, -0.261586534611],
    [0.048675135577, -0.261282572697, -0.449348330297],
    [4.889234512828, 0.140815683612, 0.431965925343],
    [2.325103014674, 0.014346238613, 0.114076396139],
    [-2.265345036308, 0.129224254079, 0.047368961466],
    [-7.317377415149, 0.430704851024, 0.212182123925],
];

const TRAP_FRAME_S10_COEFFS: [[f64; 3]; 20] = [
    [0.573948142374, -0.451321916077, 0.362184110917],
    [-0.101792526895, 0.105149745872, -0.08061079213],
    [0.568949570313, 0.703892934451, 0.529405240671],
    [-0.181428861483, 1.166814369968, 0.001525599526],
    [-0.114606018459, 0.056597656149, -0.090607277702],
    [0.378455485411, 0.26659794814, 0.324021463511],
    [-0.107421395492, 0.500194650541, 0.014380900033],
    [-0.047459361096, -0.067827883459, -0.240708652051],
    [-0.29769829471, -0.391004872403, -0.388782587345],
    [-0.122851799237, -0.204998631027, -0.015104856294],
    [-0.08408055666, -0.05253652706, -0.063743126394],
    [0.275002638374, -0.052118159759, 0.217978280667],
    [-0.032787056256, 0.078261318958, 0.056174098756],
    [-0.01111395524, -0.356573451256, -0.172066343275],
    [-0.138966052459, -0.494891499158, -0.189265786542],
    [0.032044665218, -0.203739950318, 0.163903654641],
    [-0.197120490061, -0.758664661471, -0.461086897371],
    [-0.064893094851, -0.571100352747, -0.151198430088],
    [0.230571484089, 0.072449135621, 0.381451053118],
    [0.542487528076, 0.890581243887, 0.92547268061],
];

const NORMAL_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 4] = [
    [0.909526038224, 0.86705106382, 0.842845439329],
    [0.013151344587, -0.108638057067, -0.26816323145],
    [-0.036299690305, 0.224217944829, 0.356223687322],
    [0.110794315897, -0.009285518926, -0.022619080221],
];

const LINK_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 4] = [
    [0.811132560119, 0.885048804672, 1.10289318929],
    [-0.227424910492, -0.140722047774, -0.28447050057],
    [0.240481937717, 0.034434903976, 0.041150962426],
    [-0.043142073354, 0.09024302193, 0.065166074172],
];

const SPELL_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 4] = [
    [0.779867923374, 0.813009808635, 0.868771877458],
    [-0.312570132756, -0.079889086054, -0.163547158514],
    [0.451793791765, 0.138651932158, 0.067471921637],
    [-0.042993145406, 0.061538450766, 0.168862375871],
];

const TRAP_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 4] = [
    [0.995228883252, 0.783212809217, 0.89502068625],
    [-0.210117256571, -0.157384499967, -0.217347088294],
    [0.097085028664, 0.230994741313, 0.275334143067],
    [0.068105980343, 0.016498446995, -0.064743555454],
];

const EFFECT_BOX_S10_COEFFS: [[f64; 3]; 20] = [
    [0.945482018662, 1.035675004392, 0.938316234513],
    [-0.064582682236, -0.270834820798, -0.248975722061],
    [-0.145686758553, -0.500614641904, -0.467694413609],
    [0.047148625032, 0.096284341278, 0.116252814031],
    [-0.03599133944, -0.160981176616, -0.141755020388],
    [-0.069988702506, -0.161794638648, -0.193633477831],
    [0.068841986353, 0.210135902659, 0.175405177354],
    [0.111145823345, 0.337607352476, 0.3509994063],
    [0.068006116903, 0.151227104541, 0.165425011275],
    [-0.060509108174, -0.253039748227, -0.249799758761],
    [0.02694044457, 0.091265455775, 0.099420215849],
    [-0.003640011631, 0.119000055528, 0.052022648497],
    [0.084546893485, 0.297368291966, 0.235139510004],
    [0.100087420673, 0.376449892997, 0.351698767313],
    [0.04972608346, 0.143888562284, 0.131777235898],
    [-0.061728821874, -0.218719051379, -0.230606331811],
    [0.103241042005, 0.299235165871, 0.36288317691],
    [-0.022396336886, -0.109756061682, -0.050557210794],
    [-0.139774850429, -0.447034929821, -0.402594818289],
    [-0.222160069125, -0.653804528633, -0.627350833672],
];

const FUSION_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 20] = [
    [1.067757104143, 0.922247154475, 1.152520454207],
    [-0.194004381914, -0.124372239721, -0.250002874547],
    [-0.44182272783, -0.449644815354, -0.501568025139],
    [0.137730527755, 0.251101411892, 0.089045628513],
    [-0.125018630574, -0.067714243077, -0.177826349058],
    [-0.182124065703, -0.234178715914, -0.073991133972],
    [0.182701282847, 0.179519387206, 0.311604264107],
    [0.321053566076, 0.341637577724, 0.016819030535],
    [0.130460748523, 0.164995963578, -0.03764235006],
    [-0.321068410693, -0.320564302068, -0.345459133403],
    [0.041888112492, 0.0534053537, 0.020264446114],
    [0.02377842942, -0.068870198947, 0.247596531344],
    [0.214614729509, 0.135353633948, 0.458439805319],
    [0.326940097741, 0.29454730563, 0.291631974016],
    [0.107936749934, 0.080892492368, 0.151361630946],
    [-0.278112951971, -0.323244810512, -0.151943696335],
    [0.442213615274, 0.487937908694, 0.229487322826],
    [0.028141408924, 0.054999953626, -0.015817533248],
    [-0.336829800926, -0.336588450847, -0.250137861508],
    [-0.569328758871, -0.589512199816, -0.394738535436],
];

const RITUAL_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 20] = [
    [1.184704671097, 1.099221647434, 1.171179963783],
    [-0.428452065741, -0.275413419867, -0.189559979894],
    [-0.497802731799, -0.355584057013, -0.329313159458],
    [-0.243780278619, -0.198976920832, -0.279739297719],
    [-0.323010718959, -0.23487693992, -0.218427527706],
    [0.038975960638, 0.045229847162, 0.130569223199],
    [0.254354355099, 0.184294166161, 0.196133963778],
    [0.201883598742, 0.098634454158, -0.102676342937],
    [0.048509600632, -0.007250990157, -0.161620514851],
    [-0.225164449565, -0.205915341041, -0.296395063593],
    [-0.004734504611, -0.062791068483, -0.168794966352],
    [0.456862677254, 0.338669834704, 0.418684043572],
    [0.580705662357, 0.428184861209, 0.478853994533],
    [0.481596827358, 0.347763703826, 0.305549188142],
    [0.269651695255, 0.201231369015, 0.195732097492],
    [-0.0290387315, -0.014339425582, 0.025571528359],
    [0.057607691079, 0.072271555026, 0.065212939436],
    [-0.242380064809, -0.122686637678, -0.017519083195],
    [-0.489913284725, -0.287096867686, -0.09256332401],
    [-0.645166229624, -0.386328456244, -0.123763341384],
];

const SYNCHRO_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 20] = [
    [1.239801584032, 1.328887768613, 1.380352166735],
    [-0.315367747345, -0.400284867969, -0.513596723759],
    [-0.413543279765, -0.502806036096, -0.359414786483],
    [0.051144977179, 0.057949095093, -0.233313779351],
    [-0.180907555381, -0.248166552111, -0.333756237639],
    [-0.136094435438, -0.128641478729, 0.001571214426],
    [0.169664754656, 0.203885476299, 0.114693851526],
    [0.379649209801, 0.392921057348, 0.436668830994],
    [0.182127733349, 0.15439119294, 0.168506833641],
    [-0.12446447792, -0.245823771305, -0.088687704569],
    [0.120195357204, 0.110488063269, 0.109221249362],
    [0.119300692134, 0.201225274602, 0.349090979387],
    [0.266166279916, 0.323022540562, 0.37187013831],
    [0.347308313052, 0.427186547111, 0.474675439294],
    [0.131364066741, 0.141577735108, 0.200554046571],
    [-0.142557125378, -0.222869604668, -0.057076451149],
    [0.171448004286, 0.266104637977, 0.064987900541],
    [-0.188412661413, -0.157736865471, -0.290384192491],
    [-0.44606709784, -0.469688606923, -0.519644383821],
    [-0.58760385498, -0.636785667768, -0.640489938747],
];

const TOKEN_EFFECT_BOX_S10_COEFFS: [[f64; 3]; 20] = [
    [1.767563495127, 0.676028784638, 0.603248905098],
    [-2.412946295205, -0.479513696621, 0.107339243666],
    [1.911617154889, 1.303076527937, 0.011254337117],
    [0.171199565418, 0.861915592644, 0.995211509923],
    [-0.838233046759, -0.082189076956, 0.098745925612],
    [-0.152775016471, -0.057962817481, -0.036277090017],
    [-0.503686199655, -0.422181305409, -0.074718413661],
    [-1.586376785939, -0.948332108737, -0.08273063019],
    [-0.031993903961, -0.051956784531, -0.231614629874],
    [-0.234737744534, -0.767795081965, -0.734799978532],
    [2.266090659433, 0.707803981521, 0.083497230993],
    [0.080024099792, -0.308551463857, -0.002868917046],
    [-0.002981246045, -0.728066488574, -0.584039420257],
    [-1.381820167393, -0.77855871092, -0.034780774123],
    [0.041951311614, -0.045145928544, -0.384121116952],
    [-0.197227307636, -0.546175630481, -0.734378792549],
    [0.561323553955, 0.377748500401, 0.399580714428],
    [1.724753538366, 1.331080827262, 0.465596311703],
    [0.888246130739, 0.927417851121, 0.517925383865],
    [-0.894321576296, 0.036207257066, 0.640422902916],
];

/// Evaluates `alixsep/yugilife`'s canonical polynomial color preset on a single RGB pixel `[r, g, b]`
/// (ported from `applyCanonicalPolynomialPreset` in `packages/yugilife-core/src/color-grading.ts`).
#[inline]
pub fn apply_yugilife_polynomial_rgb(rgb: [u8; 3], preset: YugilifePresetName) -> [u8; 3] {
    if preset == YugilifePresetName::EffectFrameIdentityS10 {
        return rgb;
    }
    let coeffs = preset.coefficients();
    let r = (rgb[0] as f64) / 255.0;
    let g = (rgb[1] as f64) / 255.0;
    let b = (rgb[2] as f64) / 255.0;

    let mut terms = [1.0f64; 20];
    terms[1] = r;
    terms[2] = g;
    terms[3] = b;
    if coeffs.len() >= 10 {
        let r2 = r * r;
        let g2 = g * g;
        let b2 = b * b;
        let rg = r * g;
        let rb = r * b;
        let gb = g * b;
        terms[4] = r2;
        terms[5] = rg;
        terms[6] = rb;
        terms[7] = g2;
        terms[8] = gb;
        terms[9] = b2;
        if coeffs.len() >= 20 {
            terms[10] = r2 * r;
            terms[11] = r2 * g;
            terms[12] = r2 * b;
            terms[13] = r * g2;
            terms[14] = rg * b;
            terms[15] = r * b2;
            terms[16] = g2 * g;
            terms[17] = g2 * b;
            terms[18] = g * b2;
            terms[19] = b2 * b;
        }
    }

    let mut out = [0u8; 3];
    for ch in 0..3 {
        let mut sum = 0.0f64;
        for (term_idx, coeff) in coeffs.iter().enumerate() {
            sum += terms[term_idx] * coeff[ch];
        }
        out[ch] = (sum * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Percent-encodes raw SVG XML into a standards-compliant `data:image/svg+xml;utf8,...` URI
/// that renders natively in `<img src="...">` and `<image href="...">` without external files.
pub fn encode_svg_data_uri(svg_xml: &str) -> String {
    let mut out = String::with_capacity(svg_xml.len() + 64);
    out.push_str("data:image/svg+xml;utf8,");
    for ch in svg_xml.chars() {
        match ch {
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '"' => out.push('\''),
            '\n' | '\r' => out.push(' '),
            '&' => out.push_str("%26"),
            _ => out.push(ch),
        }
    }
    out
}

/// Generates a Series-10 `813x1185` SVG frame data URI wrapping the pre-composited `alixsep/yugilife`
/// layer tree (`cardBackground`, `border`, `frameTexture` / `pendulumFrameTextures` / `xyzFrame` / `linkFrame`,
/// `outerBevel`, `titleBevel`, `artworkBoxShadow`, `artworkBox`, `pendulumEffectBox`, `pendulumScaleMarkerLeft/Right`,
/// `effectBoxTexture`, `effectBorderShadow`, `effectBorder`, and `sticker`), matching `serializeCardSvg`
/// in `packages/yugilife-core/src/svg-export.ts`.
#[cfg(not(target_arch = "wasm32"))]
fn build_yugilife_frame_svg_data_uri(variant: &str, preset_name: &str, webp_uri: &str) -> String {
    let svg = format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 813 1185" width="813" height="1185" data-yugilife-series="10" data-yugilife-variant="{variant}" data-yugilife-preset="{preset}">"##,
            r##"<image href="{webp}" x="0" y="0" width="813" height="1185" preserveAspectRatio="none"/>"##,
            r##"</svg>"##,
        ),
        variant = variant,
        preset = preset_name,
        webp = webp_uri,
    );
    encode_svg_data_uri(&svg)
}

#[cfg(not(target_arch = "wasm32"))]
fn build_yugilife_orb_svg_data_uri(
    webp_uri: &str,
    kanji_path: &str,
    label_path: &str,
    label: &str,
    kanji: &str,
) -> String {
    let svg = format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 76 76" width="76" height="76" data-yugilife-asset="attribute-orb" data-label="{label}" data-kanji="{kanji}">"##,
            r##"<image href="{webp}" x="0" y="0" width="76" height="76"/>"##,
            r##"<path d="{k_path}" fill="#ffffff"/>"##,
            r##"<path d="{l_path}" fill="#ffffff"/>"##,
            r##"</svg>"##,
        ),
        webp = webp_uri,
        k_path = kanji_path,
        l_path = label_path,
        label = label,
        kanji = kanji,
    );
    encode_svg_data_uri(&svg)
}

#[cfg(not(target_arch = "wasm32"))]
fn build_yugilife_property_icon_svg_data_uri(webp_uri: &str) -> String {
    let svg = format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 44 44" width="44" height="44" data-yugilife-asset="property-icon">"##,
            r##"<image href="{webp}" x="0" y="0" width="44" height="44"/>"##,
            r##"</svg>"##,
        ),
        webp = webp_uri,
    );
    encode_svg_data_uri(&svg)
}

#[cfg(not(target_arch = "wasm32"))]
fn build_yugilife_bracket_svg_data_uri(path_d: &str) -> String {
    let svg = format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 348 56" width="348" height="56" data-yugilife-asset="spell-trap-bracket">"##,
            r##"<path d="{path_d}" fill="#111111"/>"##,
            r##"</svg>"##,
        ),
        path_d = path_d,
    );
    encode_svg_data_uri(&svg)
}

#[cfg(not(target_arch = "wasm32"))]
fn build_yugilife_star_svg_data_uri(webp_uri: &str) -> String {
    let svg = format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 49 49" width="49" height="49" data-yugilife-asset="star-orb">"##,
            r##"<image href="{webp}" x="0" y="0" width="49" height="49"/>"##,
            r##"</svg>"##,
        ),
        webp = webp_uri,
    );
    encode_svg_data_uri(&svg)
}

#[cfg(not(target_arch = "wasm32"))]
fn build_yugilife_arrow_svg_data_uri(w: i32, h: i32, webp_uri: &str) -> String {
    let svg = format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" data-yugilife-asset="link-arrow">"##,
            r##"<image href="{webp}" x="0" y="0" width="{w}" height="{h}"/>"##,
            r##"</svg>"##,
        ),
        w = w,
        h = h,
        webp = webp_uri,
    );
    encode_svg_data_uri(&svg)
}

/// Generates a deterministic, non-copyrighted procedural SVG artwork placeholder data URI
/// for cards without remote artwork or while queued in the 15 cards/sec rate limiter.
pub fn build_yugilife_placeholder_artwork_data_uri(
    card_id: u32,
    primary_hex: &str,
    secondary_hex: &str,
) -> String {
    let hue_offset = (card_id % 360) as i32;
    let r_inner = 70 + (card_id % 45);
    let pri_clean = primary_hex.strip_prefix('#').unwrap_or(primary_hex);
    let sec_clean = secondary_hex.strip_prefix('#').unwrap_or(secondary_hex);
    format!(
        concat!(
            "data:image/svg+xml;utf8,",
            "%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 320 320' width='320' height='320' data-yugilife-placeholder='true' data-card-id='{cid}'%3E",
            "%3Cdefs%3E",
            "%3CradialGradient id='ph-g' cx='50%25' cy='50%25' r='65%25'%3E",
            "%3Cstop offset='0%25' stop-color='%23{pri}'/%3E%3Cstop offset='60%25' stop-color='%23{sec}'/%3E%3Cstop offset='100%25' stop-color='%230B0F19'/%3E",
            "%3C/radialGradient%3E",
            "%3C/defs%3E",
            "%3Crect width='320' height='320' fill='url(%23ph-g)'/%3E",
            "%3Ccircle cx='160' cy='160' r='118' fill='none' stroke='%23F8FAFC' stroke-opacity='0.22' stroke-width='2.5'/%3E",
            "%3Ccircle cx='160' cy='160' r='{r_in}' fill='none' stroke='%23FDE68A' stroke-opacity='0.32' stroke-width='2' stroke-dasharray='10 6' transform='rotate({rot} 160 160)'/%3E",
            "%3Cpolygon points='160,56 250,212 70,212' fill='none' stroke='%23E2E8F0' stroke-opacity='0.24' stroke-width='2'/%3E",
            "%3Cpolygon points='160,264 250,108 70,108' fill='none' stroke='%23E2E8F0' stroke-opacity='0.24' stroke-width='2'/%3E",
            "%3C/svg%3E",
        ),
        cid = card_id,
        pri = pri_clean,
        sec = sec_clean,
        r_in = r_inner,
        rot = hue_offset,
    )
}

/// Precomputed static procedural SVG Data-URIs for all Series-10 frames, orbs, brackets, icons, stars, and link arrows.
pub struct YugilifeGeneratedAssets {
    pub frame_normal: String,
    pub frame_effect: String,
    pub frame_ritual: String,
    pub frame_fusion: String,
    pub frame_synchro: String,
    pub frame_xyz: String,
    pub frame_pendulum_normal: String,
    pub frame_pendulum_effect: String,
    pub frame_pendulum_ritual: String,
    pub frame_pendulum_fusion: String,
    pub frame_pendulum_synchro: String,
    pub frame_pendulum_xyz: String,
    pub frame_link: String,
    pub frame_token: String,
    pub frame_spell: String,
    pub frame_trap: String,

    pub orb_spell: String,
    pub orb_trap: String,
    pub orb_dark: String,
    pub orb_light: String,
    pub orb_earth: String,
    pub orb_water: String,
    pub orb_fire: String,
    pub orb_wind: String,
    pub orb_divine: String,

    pub icon_quickplay: String,
    pub icon_counter: String,
    pub icon_continuous: String,
    pub icon_field: String,
    pub icon_equip: String,
    pub icon_ritual: String,

    pub bracket_spell_normal: String,
    pub bracket_spell_quickplay: String,
    pub bracket_spell_continuous: String,
    pub bracket_spell_equip: String,
    pub bracket_spell_field: String,
    pub bracket_spell_ritual: String,
    pub bracket_trap_normal: String,
    pub bracket_trap_continuous: String,
    pub bracket_trap_counter: String,

    pub star_level: String,
    pub star_rank: String,

    pub arrow_top: String,
    pub arrow_bottom: String,
    pub arrow_left: String,
    pub arrow_right: String,
    pub arrow_top_left: String,
    pub arrow_top_right: String,
    pub arrow_bottom_left: String,
    pub arrow_bottom_right: String,

    pub arrow_inactive_top: String,
    pub arrow_inactive_bottom: String,
    pub arrow_inactive_left: String,
    pub arrow_inactive_right: String,
    pub arrow_inactive_top_left: String,
    pub arrow_inactive_top_right: String,
    pub arrow_inactive_bottom_left: String,
    pub arrow_inactive_bottom_right: String,
}

static GENERATED_ASSETS: OnceLock<YugilifeGeneratedAssets> = OnceLock::new();

#[cfg(target_arch = "wasm32")]
pub fn yugilife_assets() -> &'static YugilifeGeneratedAssets {
    GENERATED_ASSETS.get_or_init(|| YugilifeGeneratedAssets {
        frame_normal: "/s10/frame-normal.webp".to_string(),
        frame_effect: "/s10/frame-effect.webp".to_string(),
        frame_ritual: "/s10/frame-ritual.webp".to_string(),
        frame_fusion: "/s10/frame-fusion.webp".to_string(),
        frame_synchro: "/s10/frame-synchro.webp".to_string(),
        frame_xyz: "/s10/frame-xyz.webp".to_string(),
        frame_pendulum_normal: "/s10/frame-pendulum-normal.webp".to_string(),
        frame_pendulum_effect: "/s10/frame-pendulum-effect.webp".to_string(),
        frame_pendulum_ritual: "/s10/frame-pendulum-ritual.webp".to_string(),
        frame_pendulum_fusion: "/s10/frame-pendulum-fusion.webp".to_string(),
        frame_pendulum_synchro: "/s10/frame-pendulum-synchro.webp".to_string(),
        frame_pendulum_xyz: "/s10/frame-pendulum-xyz.webp".to_string(),
        frame_link: "/s10/frame-link.webp".to_string(),
        frame_token: "/s10/frame-token.webp".to_string(),
        frame_spell: "/s10/frame-spell.webp".to_string(),
        frame_trap: "/s10/frame-trap.webp".to_string(),

        orb_spell: "/s10/orb-spell.svg".to_string(),
        orb_trap: "/s10/orb-trap.svg".to_string(),
        orb_dark: "/s10/orb-dark.svg".to_string(),
        orb_light: "/s10/orb-light.svg".to_string(),
        orb_earth: "/s10/orb-earth.svg".to_string(),
        orb_water: "/s10/orb-water.svg".to_string(),
        orb_fire: "/s10/orb-fire.svg".to_string(),
        orb_wind: "/s10/orb-wind.svg".to_string(),
        orb_divine: "/s10/orb-divine.svg".to_string(),

        icon_quickplay: "/s10/icon-quickplay.webp".to_string(),
        icon_counter: "/s10/icon-counter.webp".to_string(),
        icon_continuous: "/s10/icon-continuous.webp".to_string(),
        icon_field: "/s10/icon-field.webp".to_string(),
        icon_equip: "/s10/icon-equip.webp".to_string(),
        icon_ritual: "/s10/icon-ritual.webp".to_string(),

        bracket_spell_normal: "/s10/bracket-spell-normal.svg".to_string(),
        bracket_spell_quickplay: "/s10/bracket-spell-icon.svg".to_string(),
        bracket_spell_continuous: "/s10/bracket-spell-icon.svg".to_string(),
        bracket_spell_equip: "/s10/bracket-spell-icon.svg".to_string(),
        bracket_spell_field: "/s10/bracket-spell-icon.svg".to_string(),
        bracket_spell_ritual: "/s10/bracket-spell-icon.svg".to_string(),
        bracket_trap_normal: "/s10/bracket-trap-normal.svg".to_string(),
        bracket_trap_continuous: "/s10/bracket-trap-icon.svg".to_string(),
        bracket_trap_counter: "/s10/bracket-trap-icon.svg".to_string(),

        star_level: "/s10/star-level.webp".to_string(),
        star_rank: "/s10/star-rank.webp".to_string(),

        arrow_top: "/s10/arrow-active-top.webp".to_string(),
        arrow_bottom: "/s10/arrow-active-bottom.webp".to_string(),
        arrow_left: "/s10/arrow-active-left.webp".to_string(),
        arrow_right: "/s10/arrow-active-right.webp".to_string(),
        arrow_top_left: "/s10/arrow-active-top-left.webp".to_string(),
        arrow_top_right: "/s10/arrow-active-top-right.webp".to_string(),
        arrow_bottom_left: "/s10/arrow-active-bottom-left.webp".to_string(),
        arrow_bottom_right: "/s10/arrow-active-bottom-right.webp".to_string(),

        arrow_inactive_top: "/s10/arrow-inactive-top.webp".to_string(),
        arrow_inactive_bottom: "/s10/arrow-inactive-bottom.webp".to_string(),
        arrow_inactive_left: "/s10/arrow-inactive-left.webp".to_string(),
        arrow_inactive_right: "/s10/arrow-inactive-right.webp".to_string(),
        arrow_inactive_top_left: "/s10/arrow-inactive-top-left.webp".to_string(),
        arrow_inactive_top_right: "/s10/arrow-inactive-top-right.webp".to_string(),
        arrow_inactive_bottom_left: "/s10/arrow-inactive-bottom-left.webp".to_string(),
        arrow_inactive_bottom_right: "/s10/arrow-inactive-bottom-right.webp".to_string(),
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn yugilife_assets() -> &'static YugilifeGeneratedAssets {
    GENERATED_ASSETS.get_or_init(|| YugilifeGeneratedAssets {
        frame_normal: build_yugilife_frame_svg_data_uri(
            "normal",
            "normal-frame-s10",
            FRAME_NORMAL_WEBP_URI,
        ),
        frame_effect: build_yugilife_frame_svg_data_uri(
            "effect",
            "effect-frame-s10",
            FRAME_EFFECT_WEBP_URI,
        ),
        frame_ritual: build_yugilife_frame_svg_data_uri(
            "ritual",
            "ritual-frame-s10",
            FRAME_RITUAL_WEBP_URI,
        ),
        frame_fusion: build_yugilife_frame_svg_data_uri(
            "fusion",
            "fusion-frame-s10",
            FRAME_FUSION_WEBP_URI,
        ),
        frame_synchro: build_yugilife_frame_svg_data_uri(
            "synchro",
            "synchro-frame-s10",
            FRAME_SYNCHRO_WEBP_URI,
        ),
        frame_xyz: build_yugilife_frame_svg_data_uri("xyz", "xyz-frame-s10", FRAME_XYZ_WEBP_URI),
        frame_pendulum_normal: build_yugilife_frame_svg_data_uri(
            "pendulum-normal",
            "normal-frame-s10+spell-frame-s10",
            FRAME_PENDULUM_NORMAL_WEBP_URI,
        ),
        frame_pendulum_effect: build_yugilife_frame_svg_data_uri(
            "pendulum-effect",
            "effect-frame-s10+spell-frame-s10",
            FRAME_PENDULUM_EFFECT_WEBP_URI,
        ),
        frame_pendulum_ritual: build_yugilife_frame_svg_data_uri(
            "pendulum-ritual",
            "ritual-frame-s10+spell-frame-s10",
            FRAME_PENDULUM_RITUAL_WEBP_URI,
        ),
        frame_pendulum_fusion: build_yugilife_frame_svg_data_uri(
            "pendulum-fusion",
            "fusion-frame-s10+spell-frame-s10",
            FRAME_PENDULUM_FUSION_WEBP_URI,
        ),
        frame_pendulum_synchro: build_yugilife_frame_svg_data_uri(
            "pendulum-synchro",
            "synchro-frame-s10+spell-frame-s10",
            FRAME_PENDULUM_SYNCHRO_WEBP_URI,
        ),
        frame_pendulum_xyz: build_yugilife_frame_svg_data_uri(
            "pendulum-xyz",
            "xyz-frame-s10+spell-frame-s10",
            FRAME_PENDULUM_XYZ_WEBP_URI,
        ),
        frame_link: build_yugilife_frame_svg_data_uri(
            "link",
            "link-frame-s10",
            FRAME_LINK_WEBP_URI,
        ),
        frame_token: build_yugilife_frame_svg_data_uri(
            "token",
            "token-frame-s10",
            FRAME_TOKEN_WEBP_URI,
        ),
        frame_spell: build_yugilife_frame_svg_data_uri(
            "spell",
            "spell-frame-s10",
            FRAME_SPELL_WEBP_URI,
        ),
        frame_trap: build_yugilife_frame_svg_data_uri(
            "trap",
            "trap-frame-s10",
            FRAME_TRAP_WEBP_URI,
        ),

        orb_spell: build_yugilife_orb_svg_data_uri(
            ORB_SPELL_WEBP_URI,
            ORB_SPELL_KANJI_PATH,
            ORB_SPELL_LABEL_PATH,
            "SPELL",
            "魔",
        ),
        orb_trap: build_yugilife_orb_svg_data_uri(
            ORB_TRAP_WEBP_URI,
            ORB_TRAP_KANJI_PATH,
            ORB_TRAP_LABEL_PATH,
            "TRAP",
            "罠",
        ),
        orb_dark: build_yugilife_orb_svg_data_uri(
            ORB_DARK_WEBP_URI,
            ORB_DARK_KANJI_PATH,
            ORB_DARK_LABEL_PATH,
            "DARK",
            "闇",
        ),
        orb_light: build_yugilife_orb_svg_data_uri(
            ORB_LIGHT_WEBP_URI,
            ORB_LIGHT_KANJI_PATH,
            ORB_LIGHT_LABEL_PATH,
            "LIGHT",
            "光",
        ),
        orb_earth: build_yugilife_orb_svg_data_uri(
            ORB_EARTH_WEBP_URI,
            ORB_EARTH_KANJI_PATH,
            ORB_EARTH_LABEL_PATH,
            "EARTH",
            "地",
        ),
        orb_water: build_yugilife_orb_svg_data_uri(
            ORB_WATER_WEBP_URI,
            ORB_WATER_KANJI_PATH,
            ORB_WATER_LABEL_PATH,
            "WATER",
            "水",
        ),
        orb_fire: build_yugilife_orb_svg_data_uri(
            ORB_FIRE_WEBP_URI,
            ORB_FIRE_KANJI_PATH,
            ORB_FIRE_LABEL_PATH,
            "FIRE",
            "炎",
        ),
        orb_wind: build_yugilife_orb_svg_data_uri(
            ORB_WIND_WEBP_URI,
            ORB_WIND_KANJI_PATH,
            ORB_WIND_LABEL_PATH,
            "WIND",
            "風",
        ),
        orb_divine: build_yugilife_orb_svg_data_uri(
            ORB_DIVINE_WEBP_URI,
            ORB_DIVINE_KANJI_PATH,
            ORB_DIVINE_LABEL_PATH,
            "DIVINE",
            "神",
        ),

        icon_quickplay: build_yugilife_property_icon_svg_data_uri(ICON_QUICKPLAY_WEBP_URI),
        icon_counter: build_yugilife_property_icon_svg_data_uri(ICON_COUNTER_WEBP_URI),
        icon_continuous: build_yugilife_property_icon_svg_data_uri(ICON_CONTINUOUS_WEBP_URI),
        icon_field: build_yugilife_property_icon_svg_data_uri(ICON_FIELD_WEBP_URI),
        icon_equip: build_yugilife_property_icon_svg_data_uri(ICON_EQUIP_WEBP_URI),
        icon_ritual: build_yugilife_property_icon_svg_data_uri(ICON_RITUAL_WEBP_URI),

        bracket_spell_normal: build_yugilife_bracket_svg_data_uri(BRACKET_SPELL_NORMAL_PATH),
        bracket_spell_quickplay: build_yugilife_bracket_svg_data_uri(BRACKET_SPELL_ICON_PATH),
        bracket_spell_continuous: build_yugilife_bracket_svg_data_uri(BRACKET_SPELL_ICON_PATH),
        bracket_spell_equip: build_yugilife_bracket_svg_data_uri(BRACKET_SPELL_ICON_PATH),
        bracket_spell_field: build_yugilife_bracket_svg_data_uri(BRACKET_SPELL_ICON_PATH),
        bracket_spell_ritual: build_yugilife_bracket_svg_data_uri(BRACKET_SPELL_ICON_PATH),
        bracket_trap_normal: build_yugilife_bracket_svg_data_uri(BRACKET_TRAP_NORMAL_PATH),
        bracket_trap_continuous: build_yugilife_bracket_svg_data_uri(BRACKET_TRAP_ICON_PATH),
        bracket_trap_counter: build_yugilife_bracket_svg_data_uri(BRACKET_TRAP_ICON_PATH),

        star_level: build_yugilife_star_svg_data_uri(STAR_LEVEL_WEBP_URI),
        star_rank: build_yugilife_star_svg_data_uri(STAR_RANK_WEBP_URI),

        arrow_top: build_yugilife_arrow_svg_data_uri(145, 46, ARROW_ACTIVE_TOP_WEBP_URI),
        arrow_bottom: build_yugilife_arrow_svg_data_uri(142, 45, ARROW_ACTIVE_BOTTOM_WEBP_URI),
        arrow_left: build_yugilife_arrow_svg_data_uri(45, 141, ARROW_ACTIVE_LEFT_WEBP_URI),
        arrow_right: build_yugilife_arrow_svg_data_uri(45, 142, ARROW_ACTIVE_RIGHT_WEBP_URI),
        arrow_top_left: build_yugilife_arrow_svg_data_uri(74, 74, ARROW_ACTIVE_TOP_LEFT_WEBP_URI),
        arrow_top_right: build_yugilife_arrow_svg_data_uri(74, 74, ARROW_ACTIVE_TOP_RIGHT_WEBP_URI),
        arrow_bottom_left: build_yugilife_arrow_svg_data_uri(
            74,
            74,
            ARROW_ACTIVE_BOTTOM_LEFT_WEBP_URI,
        ),
        arrow_bottom_right: build_yugilife_arrow_svg_data_uri(
            74,
            74,
            ARROW_ACTIVE_BOTTOM_RIGHT_WEBP_URI,
        ),

        arrow_inactive_top: build_yugilife_arrow_svg_data_uri(145, 46, ARROW_INACTIVE_TOP_WEBP_URI),
        arrow_inactive_bottom: build_yugilife_arrow_svg_data_uri(
            142,
            45,
            ARROW_INACTIVE_BOTTOM_WEBP_URI,
        ),
        arrow_inactive_left: build_yugilife_arrow_svg_data_uri(
            45,
            141,
            ARROW_INACTIVE_LEFT_WEBP_URI,
        ),
        arrow_inactive_right: build_yugilife_arrow_svg_data_uri(
            45,
            142,
            ARROW_INACTIVE_RIGHT_WEBP_URI,
        ),
        arrow_inactive_top_left: build_yugilife_arrow_svg_data_uri(
            74,
            74,
            ARROW_INACTIVE_TOP_LEFT_WEBP_URI,
        ),
        arrow_inactive_top_right: build_yugilife_arrow_svg_data_uri(
            74,
            74,
            ARROW_INACTIVE_TOP_RIGHT_WEBP_URI,
        ),
        arrow_inactive_bottom_left: build_yugilife_arrow_svg_data_uri(
            74,
            74,
            ARROW_INACTIVE_BOTTOM_LEFT_WEBP_URI,
        ),
        arrow_inactive_bottom_right: build_yugilife_arrow_svg_data_uri(
            74,
            74,
            ARROW_INACTIVE_BOTTOM_RIGHT_WEBP_URI,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yugilife_polynomial_color_grading_evaluates_all_series_10_presets() {
        let base_effect_orange = [190u8, 100, 40];
        assert_eq!(
            apply_yugilife_polynomial_rgb(
                base_effect_orange,
                YugilifePresetName::EffectFrameIdentityS10
            ),
            base_effect_orange
        );

        let normal_yellow =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::NormalFrameS10);
        let spell_teal =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::SpellFrameS10);
        let trap_magenta =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::TrapFrameS10);
        let fusion_purple =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::FusionFrameS10);
        let synchro_white =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::SynchroFrameS10);
        let ritual_blue =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::RitualFrameS10);
        let token_grey =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::TokenFrameS10);

        // Verify distinct chromatic identities produced by yugilife's Series 10 polynomials
        assert_ne!(normal_yellow, base_effect_orange);
        assert!(
            spell_teal[1] > spell_teal[0],
            "Spell frame must shift toward teal/green"
        );
        assert!(
            trap_magenta[0] > trap_magenta[1],
            "Trap frame must shift toward magenta"
        );
        assert!(
            fusion_purple[2] > base_effect_orange[2],
            "Fusion frame must increase blue channel"
        );
        assert!(
            synchro_white[0] > 170 && synchro_white[1] > 160,
            "Synchro frame must be bright silver-white"
        );
        assert!(
            ritual_blue[2] > ritual_blue[0],
            "Ritual frame must shift toward blue"
        );
        assert_ne!(token_grey, base_effect_orange);
    }

    #[test]
    fn yugilife_generated_svg_data_uris_cover_all_12_frames_and_sprites() {
        let assets = yugilife_assets();
        for uri in [
            &assets.frame_normal,
            &assets.frame_effect,
            &assets.frame_ritual,
            &assets.frame_fusion,
            &assets.frame_synchro,
            &assets.frame_xyz,
            &assets.frame_pendulum_normal,
            &assets.frame_pendulum_effect,
            &assets.frame_link,
            &assets.frame_token,
            &assets.frame_spell,
            &assets.frame_trap,
        ] {
            assert!(uri.starts_with("data:image/svg+xml;utf8,"));
            assert!(uri.contains("data-yugilife-series='10'"));
        }

        // Verify all 9 attribute/spell/trap orb Data URIs preserve intact UTF-8 kanji without Latin-1 mojibake
        for (orb_uri, expected_kanji) in [
            (&assets.orb_spell, "魔"),
            (&assets.orb_trap, "罠"),
            (&assets.orb_dark, "闇"),
            (&assets.orb_light, "光"),
            (&assets.orb_earth, "地"),
            (&assets.orb_water, "水"),
            (&assets.orb_fire, "炎"),
            (&assets.orb_wind, "風"),
            (&assets.orb_divine, "神"),
        ] {
            assert!(
                orb_uri.contains(expected_kanji),
                "Expected orb Data URI to contain intact UTF-8 kanji '{expected_kanji}', got {orb_uri}"
            );
            assert!(
                !orb_uri.contains('ç') && !orb_uri.contains('é'),
                "Orb Data URI must not contain Latin-1 mojibake: {orb_uri}"
            );
        }
    }
}
