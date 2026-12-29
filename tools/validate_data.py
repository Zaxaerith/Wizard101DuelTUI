# -*- coding: utf-8 -*-
# SPDX-License-Identifier: GPL-3.0-only
from collections import Counter
from pathlib import Path
import json,re,sys
ROOT=Path(__file__).resolve().parents[1];DATA=ROOT/'assets/data';I18N=ROOT/'assets/i18n/i18n.v1.json'
LOCALES=('zh-CN','zh-TW','en','ja');SCHOOLS={'fire','ice','storm','myth','life','death','balance','universal'}
SOURCES={'trained','treasure_card','item_card','pet_card'};TARGETS={'single_enemy','all_enemies','single_ally','all_allies','self_only','own_minion','global_field'}
EFFECTS={'damage','dot','drain','multi_hit','random_school_damage','heal','hot','self_damage','add_charm','add_ward','add_prism','add_absorb','add_dispel','add_stun_block','apply_stun','set_global','cleanse_charms','remove_wards','summon_minion','dismiss_own_minion','reshuffle','transfer_pips','gain_pips_self'}
BAD=set('♦♠♥♣❖✦');EMOJI=re.compile('[\U0001F000-\U0001FAFF\U00002600-\U000027BF]')
ASCII_WORD=re.compile('[A-Za-z]+')
ALLOWED_ZH_ASCII={'TC','HP','PvP'}
ALLOWED_ZH_TECH_ASCII={'TC','HP','PvP','LIFO'}
COMPANION_ROLES={'buffer','healer','hitter','flex'}
def read(path):return json.loads(path.read_text(encoding='utf-8-sig'))
def need(ok,msg,errors):
 if not ok:errors.append(msg)
def main():
 errors=[];docs={};schemas={'spells.v1.json':['schema_version','era','spells'],'gear.v1.json':['schema_version','decks','gear_presets','minions','companions'],'world.v1.json':['schema_version','worlds','encounters','trainers','tc_shops'],'puzzles.v1.json':['schema_version','puzzles'],'tutorials.v1.json':['schema_version','lessons']}
 for filename,required in schemas.items():
  try:doc=read(DATA/filename)
  except Exception as exc:errors.append('{}: {}'.format(filename,exc));continue
  docs[filename]=doc;need(isinstance(doc,dict),'{} must contain an object'.format(filename),errors)
  if isinstance(doc,dict):
   need(all(key in doc for key in required),'{} missing top-level fields {}'.format(filename,required),errors)
   need(doc.get('schema_version')==1,'{} schema_version must equal 1'.format(filename),errors)
 spells=docs.get('spells.v1.json',{}).get('spells',[]);ids=set();slugs=set();by_slug={};by_id={};counts=Counter()
 for spell in spells:
  need(isinstance(spell,dict),'spell entry must be an object',errors)
  if not isinstance(spell,dict):continue
  required=('id','slug','school','source_kind','pip_cost','base_accuracy','target_kind','max_copies','required_level','training_point_cost','effects','sprite_slug')
  need(all(k in spell for k in required),'spell missing fields {}'.format([k for k in required if k not in spell]),errors)
  sid=spell.get('id');slug=spell.get('slug');source=spell.get('source_kind')
  need(isinstance(sid,int) and sid>0,'spell id must be a positive integer',errors)
  need(isinstance(slug,str) and bool(slug),'spell slug must be nonempty',errors)
  if sid in ids:errors.append('duplicate spell id {}'.format(sid))
  if slug in slugs:errors.append('duplicate spell slug {}'.format(slug))
  ids.add(sid);slugs.add(slug);by_slug[slug]=spell;by_id[sid]=spell;counts[source]+=1
  need(spell.get('school') in SCHOOLS,'{} has invalid school'.format(slug),errors)
  need(source in SOURCES,'{} has invalid source_kind'.format(slug),errors)
  need(spell.get('target_kind') in TARGETS,'{} has invalid target_kind'.format(slug),errors)
  pip=spell.get('pip_cost');valid_pip=(pip=='all_pips' or isinstance(pip,dict) and set(pip)=={'fixed'} and isinstance(pip['fixed'],int) and pip['fixed']>=0)
  need(valid_pip,'{} has invalid pip_cost'.format(slug),errors)
  for field in ('base_accuracy','max_copies','required_level','training_point_cost'):
   need(isinstance(spell.get(field),int) and 0<=spell[field]<=255,'{} has invalid {}'.format(slug,field),errors)
  effects=spell.get('effects',[]);need(isinstance(effects,list),'{} effects must be a list'.format(slug),errors)
  for effect in effects if isinstance(effects,list) else []:
   need(isinstance(effect,dict) and effect.get('kind') in EFFECTS,'{} has invalid effect {}'.format(slug,effect),errors)
   if isinstance(effect,dict):
    required_effect_fields={'damage':('school','min','max','per_pip'),'dot':('school','initial_min','initial_max','tick_total','rounds','per_pip_tick_total'),'drain':('school','min','max','drain_pct'),'multi_hit':('hits',),'random_school_damage':('schools','min','max'),'heal':('min','max'),'hot':('initial','tick_total','rounds'),'self_damage':('school','amount'),'add_charm':('school','value_bp','charm_kind','target_self'),'add_ward':('school','value_bp','ward_kind','target_self'),'add_prism':('from','to'),'add_absorb':('amount',),'add_dispel':('school',),'add_stun_block':('charges',),'apply_stun':('rounds',),'set_global':('school','global_kind','value_bp'),'cleanse_charms':('positive','count'),'remove_wards':('positive','count'),'summon_minion':('minion_template_id',),'transfer_pips':('white_pips',),'gain_pips_self':('white_pips',)}
    need(all(k in effect for k in required_effect_fields.get(effect.get('kind'),())),'{} effect {} missing fields'.format(slug,effect.get('kind')),errors)
    if effect.get('school') is not None:need(effect.get('school') in SCHOOLS,'{} effect has invalid school'.format(slug),errors)
   if isinstance(effect,dict) and effect.get('kind')=='summon_minion':
    template_ids=set(x.get('id') for x in docs.get('gear.v1.json',{}).get('minions',[]))
    need(effect.get('minion_template_id') in template_ids,'{} references unknown minion {}'.format(slug,effect.get('minion_template_id')),errors)
 need(len(spells)>=255,'spell catalog has {} entries, expected at least 255'.format(len(spells)),errors)
 for source,min_count in (('treasure_card',85),('item_card',45)):
  need(counts[source]>=min_count,'{} count {} is below {}'.format(source,counts[source],min_count),errors)
 need(set(s.get('school') for s in spells if s.get('source_kind')=='trained')>=SCHOOLS-{'universal'},'trained spells do not cover all seven schools',errors)
 # Frozen classic Arc 1 numerical assertions.
 def spell(slug):return by_slug.get(slug)
 def effect(slug,kind):
  s=spell(slug);return next((e for e in s.get('effects',[]) if e.get('kind')==kind),None) if s else None
 orth=effect('orthrus','multi_hit');need(orth is not None and orth.get('hits')==[['myth',50,50],['myth',650,650]],'Orthrus must be Myth 50 + 650 two-hit',errors)
 rebirth=spell('rebirth');need(rebirth is not None and rebirth.get('pip_cost')=={'fixed':7} and rebirth.get('target_kind')=='all_allies' and effect('rebirth','add_absorb')=={'kind':'add_absorb','amount':400},'Rebirth must be 7-pip team heal with 400 absorb',errors)
 pn=effect('power_nova','damage');weak=next((e for e in (spell('power_nova') or {}).get('effects',[]) if e.get('kind')=='add_charm'),None)
 need(pn is not None and pn.get('min')==480 and pn.get('max')==480 and weak is not None and weak.get('value_bp')==-2500,'Power Nova must be 480 AOE with -25% Weakness',errors)
 fd=effect('fire_dragon','dot');need(fd is not None and fd.get('initial_min')==300 and fd.get('initial_max')==300 and fd.get('tick_total')==360 and fd.get('rounds')==3,'Fire Dragon must be 300 + 360 over three rounds',errors)
 sc=effect('scarecrow','drain');need(sc is not None and sc.get('min')==400 and sc.get('max')==400 and spell('scarecrow').get('target_kind')=='all_enemies','Scarecrow must be 400 AOE drain',errors)
 fg=effect('frost_giant','damage');need(fg is not None and fg.get('min')==475 and any(e.get('kind')=='apply_stun' for e in spell('frost_giant').get('effects',[])),'Frost Giant must be 475 AOE plus stun',errors)
 lord=effect('storm_lord','damage');need(lord is not None and lord.get('min')==690 and any(e.get('kind')=='apply_stun' for e in spell('storm_lord').get('effects',[])),'Storm Lord must be 690 AOE plus stun',errors)
 feint=effect('tc_feint','add_ward');need(feint is not None and feint.get('value_bp')==7500,'Feint TC must provide +75%',errors)
 gear=docs.get('gear.v1.json',{});decks=gear.get('decks',[]);expected=[(20,8),(25,12),(30,16),(36,20),(45,24)]
 need(len(decks)==5,'gear catalog must contain five deck tiers',errors)
 for deck,want in zip(decks,expected):need((deck.get('max_cards'),deck.get('max_tc'))==want,'deck {} has wrong card/TC limits'.format(deck.get('id')),errors)
 for deck in decks:
  need(all(k in deck for k in ('id','max_cards','max_copies_per_spell','max_tc','item_cards')),'deck {} missing required fields'.format(deck.get('id')),errors)
  for sid in deck.get('item_cards',[]):need(sid in by_id and by_id[sid].get('source_kind')=='item_card','deck {} references invalid item {}'.format(deck.get('id'),sid),errors)
 presets=gear.get('gear_presets',[]);levels={1,12,22,30,42,50};schools=SCHOOLS-{'universal'}
 need(len(presets)==42,'expected 42 level/school gear presets, got {}'.format(len(presets)),errors)
 need(set((x.get('level'),x.get('school')) for x in presets)==set((level,school) for level in levels for school in schools),'gear presets do not cover all level/school pairs',errors)
 for preset in presets:
  stats=preset.get('stats',{});need(all(k in stats for k in ('max_hp','starting_white_pips','starting_power_pips','power_pip_chance','accuracy_bonus','damage_pct','flat_damage','resist_pct','flat_resist','outgoing_heal_pct','incoming_heal_pct','pierce_pct')),'{} has incomplete stats'.format(preset.get('id')),errors);need(stats.get('pierce_pct',0)==0,'{} has nonzero Arc 1 pierce'.format(preset.get('id')),errors)
  for sid in preset.get('item_cards',[]):need(sid in ids,'{} references unknown item {}'.format(preset.get('id'),sid),errors)
 minions=gear.get('minions',[]);minion_ids=set(x.get('id') for x in minions)
 need(len(minions)>=12,'expected at least 12 minion templates',errors)
 for m in minions:
  need(bool(m.get('id')) and m.get('school') in SCHOOLS and isinstance(m.get('max_hp'),int) and 'starting_white_pips' in m and 'starting_power_pips' in m,'invalid minion template {}'.format(m),errors)
  for sid in m.get('spells',[]):need(sid in ids,'minion {} references unknown spell {}'.format(m.get('id'),sid),errors)
 for spell_def in spells:
  for eff in spell_def.get('effects',[]):
   if isinstance(eff,dict) and eff.get('kind')=='summon_minion':need(eff.get('minion_template_id') in minion_ids,'{} references unknown minion {}'.format(spell_def.get('slug'),eff.get('minion_template_id')),errors)
 companions=gear.get('companions',[])
 need(isinstance(companions,list) and len(companions)>=7,'expected at least 7 companion definitions, got {}'.format(len(companions) if isinstance(companions,list) else 'non-list'),errors)
 companion_ids=set();companion_schools=set()
 for comp in companions if isinstance(companions,list) else []:
  need(isinstance(comp,dict),'companion entry must be an object',errors)
  if not isinstance(comp,dict):continue
  cid=comp.get('id')
  need(isinstance(cid,str) and bool(cid) and cid not in companion_ids,'duplicate or missing companion id {}'.format(cid),errors)
  companion_ids.add(cid)
  need(isinstance(comp.get('name_key'),str) and bool(comp.get('name_key')),'companion {} missing name_key'.format(cid),errors)
  need(comp.get('school') in schools,'companion {} has invalid school {}'.format(cid,comp.get('school')),errors)
  companion_schools.add(comp.get('school'))
  need(comp.get('role') in COMPANION_ROLES,'companion {} has invalid role {}'.format(cid,comp.get('role')),errors)
  need(isinstance(comp.get('min_level'),int) and comp.get('min_level',0)>=1,'companion {} has invalid min_level'.format(cid),errors)
  need(isinstance(comp.get('base_hp'),int) and comp.get('base_hp',0)>0,'companion {} has invalid base_hp'.format(cid),errors)
  need(isinstance(comp.get('hp_per_level'),int) and comp.get('hp_per_level',-1)>=0,'companion {} has invalid hp_per_level'.format(cid),errors)
  cspells=comp.get('spell_ids',[])
  need(isinstance(cspells,list) and bool(cspells),'companion {} must have non-empty spell_ids'.format(cid),errors)
  for sid in cspells if isinstance(cspells,list) else []:
   need(sid in ids,'companion {} references unknown spell {}'.format(cid,sid),errors)
  slug=comp.get('sprite_slug','')
  need(isinstance(slug,str) and bool(slug),'companion {} missing sprite_slug'.format(cid),errors)
  if isinstance(slug,str) and slug:
   sprite_path=ROOT/'assets/sprites/characters/{}.px'.format(slug)
   need(sprite_path.is_file(),'companion {} references missing character sprite {}'.format(cid,sprite_path),errors)
 need(companion_schools>=schools,'companions do not cover all seven schools',errors)
 world=docs.get('world.v1.json',{});world_ids=set(x.get('id') for x in world.get('worlds',[]))
 need(len(world.get('worlds',[]))==5,'world catalog must contain exactly five worlds',errors)
 need(len(world.get('encounters',[]))==68,'world catalog must contain exactly 68 encounters',errors)
 anchor_expected={'wizard_city':(22,25),'krokotopia':(54,61),'marleybone':(83,27),'mooshu':(114,57),'dragonspyre':(140,24)}
 for w in world.get('worlds',[]):
  need((w.get('anchor_x'),w.get('anchor_y'))==anchor_expected.get(w.get('id')),'world {} has incorrect spiral-map anchor'.format(w.get('id')),errors)
 world_counts=Counter(e.get('world_id') for e in world.get('encounters',[]))
 need(world_counts==Counter({'wizard_city':14,'krokotopia':14,'marleybone':13,'mooshu':13,'dragonspyre':14}),'encounter distribution must be 14/14/13/13/14',errors)
 encounter_ids=set(e.get('id') for e in world.get('encounters',[]))
 unlock_graph={e.get('id'):e.get('unlock_requires',[]) for e in world.get('encounters',[])}
 for encounter in world.get('encounters',[]):need(encounter.get('world_id') in world_ids,'encounter {} has unknown world'.format(encounter.get('id')),errors)
 for encounter in world.get('encounters',[]):
  need(bool(encounter.get('enemies')),'encounter {} has no enemy seats'.format(encounter.get('id')),errors)
  need(encounter.get('party_format')=='1v{}'.format(len(encounter.get('enemies',[]))),'encounter {} party format does not match enemy seats'.format(encounter.get('id')),errors)
  for req in encounter.get('unlock_requires',[]):need(req in encounter_ids and req!=encounter.get('id'),'encounter {} has invalid unlock prerequisite {}'.format(encounter.get('id'),req),errors)
  for enemy in encounter.get('enemies',[]):
   need(enemy.get('school') in SCHOOLS and isinstance(enemy.get('hp'),int) and enemy.get('hp')>0,'encounter {} has invalid enemy {}'.format(encounter.get('id'),enemy.get('name')),errors)
   for sid in enemy.get('spell_ids',[]):need(sid in ids,'encounter {} enemy {} references unknown spell {}'.format(encounter.get('id'),enemy.get('name'),sid),errors)
 # Every encounter must be reachable from a root without cycles or missing prerequisites.
 pending=set(encounter_ids);cleared=set()
 while pending:
  ready={eid for eid in pending if set(unlock_graph.get(eid,[]))<=cleared}
  if not ready:break
  cleared.update(ready);pending.difference_update(ready)
 need(not pending,'encounter unlock graph contains a cycle or deadlock: {}'.format(sorted(pending)),errors)
 malistaire=next((e for e in world.get('encounters',[]) if e.get('id')=='malistaire'),{})
 need(malistaire.get('boss_hp')==10000 and len(malistaire.get('enemies',[]))==4 and malistaire.get('enemies',[{}])[0].get('hp')==10000,'Malistaire final encounter must be 10000 HP plus three guards',errors)
 need(malistaire.get('optional_ally_seats')==3 and malistaire.get('classic_no_cheats') is True,'Malistaire final encounter must support 3 optional allies (4v4) and classic_no_cheats',errors)
 mal_boss=malistaire.get('enemies',[{}])[0] if malistaire.get('enemies') else {}
 need(mal_boss.get('resist_pct',{}).get('death',0)>0 and mal_boss.get('weakness_pct',{}).get('life',0)>0,'Malistaire must resist Death and be weak to Life',errors)
 for finale_id in ('lord_nightshade','krokopatra','meowiarty','jade_oni','malistaire'):
  fe=next((e for e in world.get('encounters',[]) if e.get('id')==finale_id),{})
  need(fe.get('optional_ally_seats',0)>=1,'world finale {} must allow at least 1 optional ally seat'.format(finale_id),errors)
 for encounter in world.get('encounters',[]):
  if len(encounter.get('enemies',[]))>=2:
   need(encounter.get('optional_ally_seats',0)>=1,'multi-enemy encounter {} must allow at least 1 optional ally seat'.format(encounter.get('id')),errors)
 for group in ('trainers','tc_shops'):
  for item in world.get(group,[]):
   need(item.get('world_id') in world_ids,'{} {} has unknown world'.format(group,item.get('id')),errors)
   for sid in item.get('spells',item.get('spell_ids',[])):need(sid in ids,'{} {} has unknown spell {}'.format(group,item.get('id'),sid),errors)
 for puzzle in docs.get('puzzles.v1.json',{}).get('puzzles',[]):
  for sid in puzzle.get('solution_spell_ids',[]):need(sid in ids,'puzzle {} has unknown spell {}'.format(puzzle.get('id'),sid),errors)
 puzzles=docs.get('puzzles.v1.json',{}).get('puzzles',[])
 need(len(puzzles)==20,'puzzle catalog must contain exactly 20 puzzles',errors)
 difficulty_counts=Counter(p.get('difficulty') for p in puzzles)
 need(difficulty_counts==Counter({'apprentice':5,'initiate':5,'adept':5,'grandmaster':5}),'puzzle difficulty distribution must be 5/5/5/5',errors)
 puzzle_ids=set()
 puzzle_seeds=set()
 for puzzle in puzzles:
  pid=puzzle.get('id'); puzzle_ids.add(pid)
  need(puzzle.get('seed') not in puzzle_seeds,'puzzle {} repeats a deterministic seed'.format(pid),errors);puzzle_seeds.add(puzzle.get('seed'))
  need(isinstance(puzzle.get('seed'),int) and isinstance(puzzle.get('max_rounds'),int) and puzzle.get('max_rounds',0)>0,'puzzle {} lacks deterministic seed or round limit'.format(pid),errors)
  scenario=puzzle.get('scenario',{});player=scenario.get('player',{}) if isinstance(scenario,dict) else {}
  need(isinstance(scenario,dict) and isinstance(player,dict) and isinstance(scenario.get('enemies'),list) and bool(scenario.get('enemies')),'puzzle {} has incomplete fixed scenario'.format(pid),errors)
  need(scenario.get('seed')==puzzle.get('seed'),'puzzle {} scenario seed does not match catalog seed'.format(pid),errors)
  need(all(isinstance(player.get(k),int) for k in ('hp','max_hp','white_pips','power_pips')),'puzzle {} has invalid player state'.format(pid),errors)
  for field in ('hand_spell_ids','deck_spell_ids','discard_spell_ids','sideboard_spell_ids'):
   for sid in player.get(field,[]):need(sid in ids,'puzzle {} {} references unknown spell {}'.format(pid,field,sid),errors)
  for enemy in scenario.get('enemies',[]) if isinstance(scenario,dict) else []:
   need(enemy.get('school') in SCHOOLS and isinstance(enemy.get('hp'),int) and isinstance(enemy.get('max_hp'),int),'puzzle {} has invalid enemy state'.format(pid),errors)
   for sid in enemy.get('spell_ids',[]):need(sid in ids,'puzzle {} enemy references unknown spell {}'.format(pid,sid),errors)
  need(bool(puzzle.get('solution_spell_ids')) and len(puzzle.get('solution_spell_ids',[]))<=puzzle.get('max_rounds',0),'puzzle {} has no bounded solution line'.format(pid),errors)
  need(set(puzzle.get('solution_spell_ids',[]))<=set(player.get('hand_spell_ids',[])),'puzzle {} solution uses a card absent from the fixed hand'.format(pid),errors)
  for sid in puzzle.get('solution_spell_ids',[]):
   definition=by_id.get(sid,{})
   supported={'damage','drain','multi_hit','random_school_damage','heal','add_charm','add_ward','add_prism','reshuffle'}
   need(any(effect.get('kind') in supported for effect in definition.get('effects',[])),'puzzle {} solution spell {} has no solver-supported effect'.format(pid,sid),errors)
 lessons=docs.get('tutorials.v1.json',{}).get('lessons',[])
 expected_drills={'pips_fizzle':3,'lifo_prism':4,'damage_types':3,'defense_tools':3,'tc_teamwork':3}
 need(len(lessons)==5,'tutorial catalog must contain exactly five lessons',errors)
 need({lesson.get('id'):len(lesson.get('drills',[])) for lesson in lessons}==expected_drills,'tutorial lessons must contain 3/4/3/3/3 drills',errors)
 drill_ids=set()
 for lesson in lessons:
  need(lesson.get('drill_ids')==[d.get('id') for d in lesson.get('drills',[])],'lesson {} drill_ids do not match drill definitions'.format(lesson.get('id')),errors)
  for drill in lesson.get('drills',[]):
   need(bool(drill.get('id')) and drill.get('id') not in drill_ids,'duplicate or missing tutorial drill {}'.format(drill.get('id')),errors)
   drill_ids.add(drill.get('id'))
 need(len(drill_ids)==16,'tutorial catalog must contain exactly 16 drills',errors)
 objective_set={drill.get('objective') for lesson in lessons for drill in lesson.get('drills',[])}
 need({'compare_white_power_pips','recognize_fizzle_refund','pay_school_cost','order_prism_traps','bypass_school_shield','resolve_double_prism','trace_lifo_wards','break_tower_with_dot','drain_through_absorb','resolve_multi_hit','place_feint','bait_dispel_with_wand','block_stun_and_reshuffle','draw_tc_after_discard','assign_four_seat_roles','coordinate_team_finisher'}<=objective_set,'tutorial objective coverage is incomplete',errors)
 try:locales=read(I18N)['locales']
 except Exception as exc:locales={};errors.append('i18n invalid: {}'.format(exc))
 need(set(locales)==set(LOCALES),'i18n must have exactly four locales {}'.format(LOCALES),errors)
 keysets=[set(locales.get(loc,{})) for loc in LOCALES]
 need(not keysets or all(keys==keysets[0] for keys in keysets[1:]),'i18n locale key sets differ',errors)
 required=set()
 for s in spells:required.add('spell.'+s['slug']);required.add('spell.'+s['slug']+'.description')
 for p in presets:required.add(p['name_key'])
 for comp in companions if isinstance(companions,list) else []:
  if isinstance(comp,dict) and comp.get('name_key'):required.add(comp['name_key'])
 for puz in puzzles:required.update(puz[k] for k in ('title_key','description_key') if puz.get(k))
 for lesson in docs.get('tutorials.v1.json',{}).get('lessons',[]):
  required.update(lesson[k] for k in ('title_key','description_key') if lesson.get(k))
  for drill in lesson.get('drills',[]):required.update(drill[k] for k in ('instruction_key','success_key') if drill.get(k))
 required.update('coach.'+tag for tag in ('wasted_high_multiplier_trap','wrong_lifo_prism_order','missed_power_pip_tempo','no_reshuffle_deck_out','overkill_resource_waste','bad_fizzle_risk','teammate_trap_collision'))
 required.update(('career.shop.title','career.trainer.title','career.gear.title'))
 for item in world.get('worlds',[])+world.get('encounters',[]):
  if item.get('name_key'):required.add(item['name_key'])
 for item in world.get('encounters',[]):
  for key in ('region_key','summary_key'):
   if item.get(key):required.add(item[key])
 for group in ('trainers','tc_shops'):
  for item in world.get(group,[]):
   if item.get('name_key'):required.add(item['name_key'])
 for loc in LOCALES:
  missing=required-set(locales.get(loc,{}));need(not missing,'{} missing {} keys'.format(loc,len(missing)),errors)
 for loc,values in locales.items():
  for key,value in values.items():
   need(isinstance(value,str),'{}.{} must be a string'.format(loc,key),errors)
   if isinstance(value,str):
    need(not BAD.intersection(value),'{}.{} has forbidden glyph'.format(loc,key),errors)
    need(EMOJI.search(value) is None,'{}.{} contains emoji'.format(loc,key),errors)
 for zh_loc in ('zh-CN','zh-TW'):
  zh_table=locales.get(zh_loc,{})
  for key,value in sorted(zh_table.items()):
   if not isinstance(value,str):continue
   strict_prefixes=('spell.','encounter.','region.','gear.','companion.','world.','trainer.','tc_shop.')
   tech_prefixes=('coach.','puzzle.','tutorial.')
   if key.startswith(strict_prefixes):
    bad_words=[w for w in ASCII_WORD.findall(value) if w not in ALLOWED_ZH_ASCII]
    need(not bad_words,'{}.{} contains untranslated ASCII words {}: {}'.format(zh_loc,key,bad_words,value),errors)
   elif key.startswith(tech_prefixes):
    bad_words=[w for w in ASCII_WORD.findall(value) if w not in ALLOWED_ZH_TECH_ASCII]
    need(not bad_words,'{}.{} contains untranslated ASCII words {}: {}'.format(zh_loc,key,bad_words,value),errors)
 # Scan all user-facing JSON text for banned symbols as well.
 for filename,doc in docs.items():
  text=json.dumps(doc,ensure_ascii=False)
  need(not BAD.intersection(text),'{} contains forbidden glyph'.format(filename),errors)
  need(EMOJI.search(text) is None,'{} contains emoji'.format(filename),errors)
 if errors:
  print('\n'.join('FAIL '+e for e in errors));return 1
 print('PASS: {} spells ({} trained, {} TC, {} item), seven schools, frozen Arc 1 assertions, five deck tiers, 42 gear profiles, 12 minion templates, {} companions, four synchronized locales'.format(len(spells),counts['trained'],counts['treasure_card'],counts['item_card'],len(companions)));return 0
if __name__=='__main__':raise SystemExit(main())
