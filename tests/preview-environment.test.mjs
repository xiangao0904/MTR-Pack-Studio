import test from 'node:test'
import assert from 'node:assert/strict'
import * as THREE from 'three'
import { PreviewEnvironment } from '../src/lib/preview-environment.ts'
import { PreviewEnvironmentMap, minecraftKeyLightDirection, minecraftSunDirection, previewLightDirection } from '../src/lib/preview-environment-map.ts'
import { defaultViewportSettings } from '../src/lib/viewport-settings.ts'

function fixture() {
  const scene=new THREE.Scene(),root=new THREE.Group(),map=new THREE.Texture(),normalMap=new THREE.Texture(),environmentMap=new THREE.Texture()
  const source=new THREE.MeshPhysicalMaterial({color:0x4599bb,map,normalMap,transparent:true,opacity:.4,alphaTest:.15,side:THREE.DoubleSide,roughness:.27,metalness:.8,clearcoat:.7,transmission:.25})
  const second=new THREE.MeshStandardMaterial({color:0xff5533})
  const mesh=new THREE.Mesh(new THREE.BoxGeometry(3,4,20),[source,second]);mesh.position.y=2;root.add(mesh);scene.add(root)
  const environment=new PreviewEnvironment(scene,environmentMap)
  return {scene,root,map,normalMap,source,second,mesh,environmentMap,environment,dispose(){environment.dispose();mesh.geometry.dispose();source.dispose();second.dispose();map.dispose();normalMap.dispose();environmentMap.dispose()}}
}

test('three preview modes clone PBR channels and preserve source textures, cutouts and shadow flags',()=>{
  const f=fixture();let sourceDisposed=0;f.map.addEventListener('dispose',()=>sourceDisposed++)
  f.environment.apply(f.root,'studio')
  const studio=f.mesh.material[0]
  assert.notEqual(studio,f.source);assert.equal(studio.color.getHex(),f.source.color.getHex());assert.equal(studio.metalness,.8);assert.equal(studio.roughness,.27);assert.equal(studio.clearcoat,.7);assert.equal(studio.transmission,.25)
  assert.equal(studio.map,f.map);assert.equal(studio.normalMap,f.normalMap)
  assert.equal(studio.alphaTest,.15);assert.equal(studio.transparent,true);assert.equal(studio.opacity,.4)
  assert.equal(f.source.color.getHex(),0x4599bb);assert.equal(f.source.clearcoat,.7)
  let studioDisposed=0;studio.addEventListener('dispose',()=>studioDisposed++)
  f.environment.apply(f.root,'material')
  const pbr=f.mesh.material[0]
  assert.equal(studioDisposed,1);assert.ok(pbr instanceof THREE.MeshPhysicalMaterial)
  assert.equal(pbr.map,f.map);assert.equal(pbr.normalMap,f.normalMap)
  assert.equal(pbr.clearcoat,.7);assert.equal(pbr.transmission,.25);assert.equal(pbr.roughness,.27);assert.equal(pbr.metalness,.8)
  assert.equal(f.scene.environment,f.environmentMap);assert.equal(f.mesh.castShadow,true);assert.equal(f.mesh.receiveShadow,true)
  f.environment.apply(f.root,'minecraft');assert.equal(f.mesh.material[0].map,f.map)
  assert.equal(f.map.magFilter,THREE.LinearFilter)
  f.environment.dispose();assert.deepEqual(f.mesh.material,[f.source,f.second]);assert.equal(f.mesh.castShadow,false);assert.equal(f.mesh.receiveShadow,false)
  assert.equal(sourceDisposed,0);assert.equal(f.scene.environment,null);f.dispose()
})

test('switching model content keeps the same lighting and scenery objects', () => {
  const f=fixture()
  f.environment.apply(f.root,'minecraft')
  const light=f.scene.getObjectByProperty('type','DirectionalLight')
  const clouds=f.scene.getObjectByName('Minecraft block clouds')
  const ground=f.scene.children.flatMap(group=>group.children).find(object=>object instanceof THREE.Mesh && Array.isArray(object.material) && object.material.length===6)
  const previousMaterial=f.mesh.material[0]
  let oldMaterialDisposals=0
  previousMaterial.addEventListener('dispose',()=>oldMaterialDisposals++)
  const shadowMap=new THREE.WebGLRenderTarget(8,8)
  light.shadow.map=shadowMap
  const nextSource=new THREE.MeshStandardMaterial({color:0x7f8fa0})
  const next=new THREE.Mesh(new THREE.BoxGeometry(4,5,26),nextSource)
  next.position.y=2
  f.root.remove(f.mesh);f.root.add(next)
  f.environment.replaceObjects(f.mesh,next,f.root)
  assert.equal(f.scene.getObjectByProperty('type','DirectionalLight'),light)
  assert.equal(light.shadow.map,shadowMap)
  assert.equal(f.scene.getObjectByName('Minecraft block clouds'),clouds)
  assert.equal(f.scene.children.flatMap(group=>group.children).find(object=>object===ground),ground)
  assert.equal(f.mesh.material[0],f.source)
  assert.equal(oldMaterialDisposals,1)
  assert.notEqual(next.material,nextSource)
  assert.equal(f.environment.updateSettings('minecraft',defaultViewportSettings('minecraft')),true)
  assert.notEqual(previousMaterial,f.mesh.material[0])
  f.environment.dispose();next.geometry.dispose();next.material.dispose();f.dispose()
})

test('cached carriage materials survive switching back and are released on eviction', () => {
  const f=fixture()
  f.environment.apply(f.root,'studio')
  const cachedMaterial=f.mesh.material[0]
  let disposals=0
  cachedMaterial.addEventListener('dispose',()=>disposals++)
  const nextSource=new THREE.MeshStandardMaterial({color:0x7491aa})
  const next=new THREE.Mesh(new THREE.BoxGeometry(2,2,3),nextSource)
  f.root.remove(f.mesh);f.root.add(next)
  f.environment.replaceObjects(f.mesh,next,f.root,true)
  assert.equal(f.mesh.material[0],cachedMaterial)
  assert.equal(disposals,0)
  f.root.remove(next);f.root.add(f.mesh)
  f.environment.replaceObjects(next,f.mesh,f.root,true)
  assert.equal(f.mesh.material[0],cachedMaterial)
  f.environment.releaseObjects(next)
  assert.equal(next.material,nextSource)
  f.environment.releaseObjects(f.mesh)
  assert.equal(disposals,1)
  f.environment.dispose();next.geometry.dispose();nextSource.dispose();f.dispose()
})

test('Minecraft ground remains one metre per tile and cleans scenery and shadow targets',()=>{
  const f=fixture();f.mesh.scale.z=45;f.mesh.position.z=300
  f.environment.apply(f.root,'minecraft')
  let ground,light
  f.scene.traverse(object=>{if(object instanceof THREE.Mesh&&Array.isArray(object.material)&&object.material.length===6)ground=object;if(object instanceof THREE.DirectionalLight)light=object})
  assert.ok(ground);const {width,height,depth}=ground.geometry.parameters
  assert.ok(width>=1800);assert.equal(width,depth);assert.equal(width/ground.material[2].map.repeat.x,1);assert.equal(depth/ground.material[2].map.repeat.y,1)
  assert.ok(Math.abs(ground.position.y+height/2+1.02)<1e-12);assert.equal(ground.position.z,300);assert.equal(ground.receiveShadow,true)
  assert.ok(ground.material[2] instanceof THREE.MeshStandardMaterial)
  let geometryDisposed=0,textureDisposed=0,shadowDisposed=0
  ground.geometry.addEventListener('dispose',()=>geometryDisposed++);ground.material[2].map.addEventListener('dispose',()=>textureDisposed++)
  light.shadow.map=new THREE.WebGLRenderTarget(8,8);light.shadow.map.addEventListener('dispose',()=>shadowDisposed++)
  f.environment.dispose();assert.equal(geometryDisposed,1);assert.equal(textureDisposed,1);assert.equal(shadowDisposed,1)
  assert.equal(f.scene.fog,null);assert.deepEqual(f.scene.children,[f.root]);f.dispose()
})

test('reflection probe follows the carriage and stays above the grass floor',()=>{
  const f=fixture();f.mesh.position.set(12,2,35)
  f.environment.apply(f.root,'minecraft')
  const position=f.environment.reflectionCapturePosition()
  assert.equal(position.x,12);assert.equal(position.z,35)
  assert.ok(position.y>=.48)
  f.environment.dispose();f.dispose()
})

test('Minecraft reflection capture excludes the model and restores visibility',()=>{
  const map=new PreviewEnvironmentMap({}),scene=new THREE.Scene(),model=new THREE.Group(),grid=new THREE.Group()
  grid.visible=false
  const position=new THREE.Vector3(2,3,4)
  let captured=false
  map.generator.fromScene=(source,_sigma,_near,_far,options)=>{
    assert.equal(source,scene);assert.equal(options.position,position)
    assert.equal(model.visible,false);assert.equal(grid.visible,false)
    captured=true
    return new THREE.WebGLRenderTarget(4,4)
  }
  const texture=map.captureMinecraftScene(scene,position,[model,grid])
  assert.equal(captured,true);assert.ok(texture instanceof THREE.Texture)
  assert.equal(model.visible,true);assert.equal(grid.visible,false)
  map.generator.fromScene=()=>{throw new Error('capture failed')}
  assert.throws(()=>map.captureMinecraftScene(scene,position,[model,grid]),/capture failed/)
  assert.equal(model.visible,true);assert.equal(grid.visible,false)
  map.dispose()
})

test('sun and light agree and shadow frustum includes model plus low-angle ground projection',()=>{
  const f=fixture(),settings={...defaultViewportSettings('minecraft'),timeOfDay:8,shadowQuality:'high',ground:false}
  f.environment.apply(f.root,'minecraft',settings)
  let light;f.scene.traverse(object=>{if(object instanceof THREE.DirectionalLight)light=object})
  assert.equal(light.shadow.mapSize.x,4096);assert.equal(light.castShadow,true)
  const direction=light.position.clone().sub(light.target.position).normalize()
  assert.ok(direction.distanceTo(minecraftSunDirection(settings))<1e-10)
  const camera=light.shadow.camera;camera.updateMatrixWorld(true)
  const bounds=new THREE.Box3().setFromObject(f.root)
  const points=[bounds.min.clone(),bounds.max.clone(),new THREE.Vector3(bounds.min.x,bounds.max.y,bounds.max.z),new THREE.Vector3(bounds.max.x,bounds.max.y,bounds.min.z)]
  for(const point of [...points])points.push(point.clone().addScaledVector(direction,-(point.y+1.02)/direction.y))
  for(const point of points){const projected=point.clone().project(camera);assert.ok(Math.abs(projected.x)<=1.001&&Math.abs(projected.y)<=1.001&&Math.abs(projected.z)<=1.001)}
  assert.equal(f.scene.children.flatMap(group=>group.children).filter(object=>object instanceof THREE.Mesh&&object.receiveShadow).length,2)
  f.dispose()
})

test('Minecraft sun offset rotates the sky and shadow light without changing the time-of-day lighting', () => {
  const f = fixture()
  const map = new PreviewEnvironmentMap({})
  const bakedDirections = []
  map.sky.bake = (_renderer, _settings, direction) => {
    bakedDirections.push(direction.clone())
    return map.sky.texture
  }
  map.skyCube.fromEquirectangularTexture = () => map.skyCube
  map.generator.fromEquirectangular = () => new THREE.WebGLRenderTarget(4, 4)
  try {
    const settings = { ...defaultViewportSettings('minecraft'), timeOfDay: 17 }
    map.update('minecraft', settings)
    f.environment.apply(f.root, 'minecraft', settings)
    const light = f.scene.getObjectByProperty('type', 'DirectionalLight')
    const intensity = light.intensity
    const color = light.color.clone()
    const direction = light.position.clone().sub(light.target.position).normalize()

    const rotated = { ...settings, sunAzimuthOffset: 180 }
    assert.equal(map.needsUpdate('minecraft', rotated), true)
    map.update('minecraft', rotated)
    assert.equal(map.needsUpdate('minecraft', rotated), false)
    light.shadow.needsUpdate = false
    assert.equal(f.environment.updateSettings('minecraft', rotated), true)
    const expected = new THREE.Vector3(-direction.x, direction.y, -direction.z)
    assert.ok(light.position.clone().sub(light.target.position).normalize().distanceTo(expected) < 1e-10)
    assert.equal(bakedDirections.length, 2)
    assert.ok(bakedDirections[1].distanceTo(expected) < 1e-10)
    assert.equal(light.shadow.needsUpdate, true)
    assert.equal(light.intensity, intensity)
    assert.ok(light.color.equals(color))
  } finally {
    map.dispose()
    f.dispose()
  }
})

test('dusk lights train surfaces warmly without a sunset direction flip',()=>{
  const f=fixture(),settings={...defaultViewportSettings('minecraft'),timeOfDay:18.25}
  f.environment.apply(f.root,'minecraft',settings)
  const light=f.scene.getObjectByProperty('type','DirectionalLight')
  const fill=f.scene.getObjectByProperty('type','HemisphereLight')
  assert.ok(light instanceof THREE.DirectionalLight)
  assert.ok(fill instanceof THREE.HemisphereLight)
  assert.ok(light.color.r>light.color.b*1.5)
  assert.ok(light.intensity>1)
  assert.ok(fill.color.r>fill.color.b*2)
  assert.ok(fill.intensity>.2)
  assert.ok(f.scene.environmentIntensity>.25)
  const direction=light.position.clone().sub(light.target.position).normalize()
  assert.ok(direction.distanceTo(minecraftKeyLightDirection(settings))<1e-10)
  const before=minecraftKeyLightDirection({...settings,timeOfDay:17.75})
  const after=minecraftKeyLightDirection({...settings,timeOfDay:18.75})
  assert.ok(before.dot(after)>.9)
  const duskFill=fill.intensity
  f.environment.updateSettings('minecraft',{...settings,timeOfDay:0})
  assert.ok(fill.intensity<duskFill*.2)
  assert.equal(f.scene.getObjectByProperty('type','HemisphereLight'),fill)
  f.dispose()
})

test('studio keeps a world-space light and environment with textured materials',()=>{
  const f=fixture();f.environment.apply(f.root,'studio')
  let light;f.scene.traverse(object=>{if(object instanceof THREE.DirectionalLight&&!light)light=object})
  const before=light.position.clone(),camera=new THREE.PerspectiveCamera();camera.rotation.y=Math.PI/2
  camera.updateMatrixWorld();assert.ok(light.position.equals(before));assert.equal(light.castShadow,true);assert.equal(f.scene.environment,f.environmentMap)
  assert.equal(f.mesh.position.y,2);assert.equal(f.mesh.scale.x,1);f.dispose()
})

test('only material mode has an optional floor; studio stays empty and Minecraft keeps its blocks',()=>{
  const f=fixture()
  const groundCount=()=>{let count=0;f.scene.traverse(object=>{if(object instanceof THREE.Mesh&&object!==f.mesh&&object.receiveShadow)count++});return count}
  f.environment.apply(f.root,'studio',{...defaultViewportSettings('studio'),ground:true});assert.equal(groundCount(),0)
  f.environment.apply(f.root,'material',{...defaultViewportSettings('material'),ground:false});assert.equal(groundCount(),0)
  f.environment.apply(f.root,'material',{...defaultViewportSettings('material'),ground:true,lightElevation:10});assert.equal(groundCount(),1)
  let ground,light
  f.scene.traverse(object=>{if(object instanceof THREE.Mesh&&object.geometry instanceof THREE.PlaneGeometry)ground=object;if(object instanceof THREE.DirectionalLight)light=object})
  assert.ok(ground);assert.equal(ground.position.y,-1.02)
  const direction=light.position.clone().sub(light.target.position).normalize(),bounds=new THREE.Box3().setFromObject(f.root),camera=light.shadow.camera
  camera.updateMatrixWorld(true)
  for(const x of [bounds.min.x,bounds.max.x])for(const y of [bounds.min.y,bounds.max.y])for(const z of [bounds.min.z,bounds.max.z]) {
    const point=new THREE.Vector3(x,y,z).addScaledVector(direction,-(y-ground.position.y)/direction.y).project(camera)
    assert.ok(Math.abs(point.x)<=1.001&&Math.abs(point.y)<=1.001&&Math.abs(point.z)<=1.001)
  }
  f.environment.apply(f.root,'minecraft',{...defaultViewportSettings('minecraft'),ground:false});assert.equal(groundCount(),1)
  f.dispose()
})

test('Minecraft keeps block clouds in one instanced draw and disposes instance buffers',()=>{
  const f=fixture(),settings=defaultViewportSettings('minecraft')
  f.environment.apply(f.root,'minecraft',settings)
  const clouds=f.scene.getObjectByName('Minecraft block clouds')
  assert.ok(clouds instanceof THREE.InstancedMesh);assert.ok(clouds.count>0)
  assert.deepEqual([clouds.geometry.parameters.width,clouds.geometry.parameters.height,clouds.geometry.parameters.depth],[16,3,16])
  const matrix=new THREE.Matrix4();clouds.getMatrixAt(0,matrix);assert.equal(matrix.elements[13],48)
  let disposed=0;clouds.addEventListener('dispose',()=>disposed++)
  f.environment.apply(f.root,'minecraft',{...settings,cloudCover:0})
  assert.equal(disposed,1);assert.equal(f.scene.getObjectByName('Minecraft block clouds'),undefined)
  f.dispose()
})

test('slider updates keep model materials, ground, clouds and shadow targets alive',()=>{
  const f=fixture(), initial=defaultViewportSettings('minecraft')
  f.environment.apply(f.root,'minecraft',initial)
  const material=f.mesh.material,clouds=f.scene.getObjectByName('Minecraft block clouds')
  let ground,light
  f.scene.traverse(object=>{if(object instanceof THREE.Mesh&&Array.isArray(object.material)&&object.material.length===6)ground=object;if(object instanceof THREE.DirectionalLight)light=object})
  const shadowMap=new THREE.WebGLRenderTarget(8,8);light.shadow.map=shadowMap
  const position=light.position.clone(),fog=f.scene.fog
  let disposed=0
  material[0].addEventListener('dispose',()=>disposed++)
  shadowMap.addEventListener('dispose',()=>disposed++)
  const changed={...initial,timeOfDay:10,lightIntensity:4,lightSize:6,environmentIntensity:1.2,indirectIntensity:.5,skyHaze:.6,cloudCover:.9}
  assert.equal(f.environment.updateSettings('minecraft',changed),true)
  assert.equal(f.mesh.material,material);assert.equal(f.scene.getObjectByName('Minecraft block clouds'),clouds)
  assert.equal(f.scene.fog,fog);assert.equal(f.scene.environmentIntensity,1.2)
  assert.equal(light.intensity,4);assert.ok(light.position.distanceTo(position)>1)
  assert.equal(light.shadow.map,shadowMap);assert.equal(disposed,0)
  assert.equal(clouds.count>0,true)
  const revisedGround=f.scene.children.flatMap(group=>group.children).find(object=>object===ground)
  assert.equal(revisedGround,ground)
  f.environment.updateSettings('minecraft',{...changed,cloudCover:0})
  assert.equal(f.scene.getObjectByName('Minecraft block clouds'),undefined)
  f.environment.dispose();f.dispose()
})

test('explicit rail floor height positions Minecraft blocks and restores the ordinary floor default',()=>{
  const f=fixture()
  f.environment.apply(f.root,'minecraft',undefined,-.27017)
  let ground
  f.scene.traverse(object=>{if(object instanceof THREE.Mesh&&Array.isArray(object.material)&&object.material.length===6)ground=object})
  assert.ok(Math.abs(ground.position.y+.5+.27017)<1e-10)
  f.environment.apply(f.root,'minecraft')
  f.scene.traverse(object=>{if(object instanceof THREE.Mesh&&Array.isArray(object.material)&&object.material.length===6)ground=object})
  assert.ok(Math.abs(ground.position.y+.5+1.02)<1e-10)
  f.dispose()
})


test('adding and removing track scenery preserves the scene floor height', () => {
  const f = fixture()
  const track = new THREE.Mesh(new THREE.BoxGeometry(3, .3, 30), new THREE.MeshStandardMaterial())
  track.position.y = -.15
  const floorY = () => {
    let value
    f.scene.traverse(object => {
      if (object instanceof THREE.Mesh && Array.isArray(object.material) && object.material.length === 6) value = object.position.y + object.geometry.parameters.height / 2
    })
    return value
  }
  f.environment.apply(f.root, 'minecraft')
  const baseline = floorY()
  f.root.add(track)
  f.environment.apply(f.root, 'minecraft')
  assert.equal(floorY(), baseline)
  f.environment.restoreMaterials()
  f.root.remove(track)
  f.environment.apply(f.root, 'minecraft')
  assert.equal(floorY(), baseline)
  track.geometry.dispose(); track.material.dispose(); f.dispose()
})
