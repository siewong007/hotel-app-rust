// The interior's materials and generated textures, listed so the lazy build
// (World.buildInterior) can make them one at a time between frames: making
// them is most of the interior's cost, and the parts' constructors, which
// reach for them, then find them cached. Every room type's variants are
// here too, so a configurator switch only builds geometry.
import { PublicMats, blossomTexture, exitTexture, glowTexture, hexArtTexture, lavenderTexture, monsteraTexture, muralTexture, noSmokingTexture, scallopWash, succulentTexture, welcomeMatTexture, wifiTexture } from './lobbyMaterials';
import { RoomMats, chevronTextures, damaskTextures, laminateTextures, weaveNormal, woodLaminate, wrinkleNormal, type HeadStyle } from './roomMaterials';

const DEFERRED_HEADS: HeadStyle[] = ['goldPiping', 'whiteStripes', 'thinStripes', 'channel'];

/** Materials needed for the lobby, stair, corridor, and initial Deluxe King showcase room. */
export function coreInteriorMaterials(): (() => unknown)[] {
  return [
    // lobby, counter, stair and corridor
    PublicMats.porcelain, PublicMats.carpet, PublicMats.laminate, PublicMats.laminateWhite, PublicMats.granite,
    PublicMats.mural, muralTexture, PublicMats.door, PublicMats.frame, PublicMats.brushed, PublicMats.stainless,
    PublicMats.acrylic, PublicMats.plaster, PublicMats.corridorWall, PublicMats.ceiling, PublicMats.darkMetal,
    PublicMats.black, PublicMats.white, PublicMats.red, PublicMats.paper, PublicMats.brass, glowTexture, scallopWash,
    exitTexture, wifiTexture, noSmokingTexture, monsteraTexture, blossomTexture,
    lavenderTexture, welcomeMatTexture, succulentTexture,
    () => hexArtTexture('navy'), () => hexArtTexture('green'),
    // shared room & initial DLX / STDQ materials
    laminateTextures, damaskTextures, weaveNormal, wrinkleNormal, chevronTextures, woodLaminate,
    RoomMats.wall, RoomMats.ceiling, RoomMats.skirting, RoomMats.floor, RoomMats.sheet, RoomMats.pillow,
    RoomMats.runner, RoomMats.skirt, RoomMats.divan, RoomMats.laminate, RoomMats.gold, RoomMats.chrome,
    RoomMats.ceramic, RoomMats.mirror, RoomMats.frosted, RoomMats.tileWall, RoomMats.tileFloor,
    RoomMats.plasticGreen, RoomMats.blackGloss, RoomMats.blackMatte, RoomMats.acCream, RoomMats.phone,
    RoomMats.white, RoomMats.towel, RoomMats.bottle, RoomMats.bin,
    () => RoomMats.headboard('tufted'), () => RoomMats.headboardSide('tufted'),
    () => RoomMats.curtain('navy'), () => RoomMats.curtain('sage'),
    () => RoomMats.showerCurtain('blue'), () => RoomMats.showerCurtain('white'),
    () => RoomMats.goldLeaf('banana'),
  ];
}

/** Materials only used when switching to SUP, FR, or FS in the room configurator. */
export function deferredRoomMaterials(): (() => unknown)[] {
  return [
    ...DEFERRED_HEADS.flatMap((h) => [() => RoomMats.headboard(h), () => RoomMats.headboardSide(h)]),
    () => RoomMats.goldLeaf('wheat'),
  ];
}

export function interiorMaterials(): (() => unknown)[] {
  return [...coreInteriorMaterials(), ...deferredRoomMaterials()];
}
