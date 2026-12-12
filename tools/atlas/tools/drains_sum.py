import re,sys
f=sys.argv[1]
rows=[]
cur={}
for line in open(f,encoding='utf-8',errors='replace'):
    t=line[11:19]
    m=re.search(r'gpu drains: per frame \[(.*)\] frames=(\d+)',line)
    if m:
        d={}
        body=m.group(1)
        for k,v in re.findall(r'(\w+) ([\d.]+)(?=,|$)',body): d[k]=float(v)
        g=re.search(r'graphics_queue lists ([\d.]+) submits ([\d.]+) draws (\d+) dispatches (\d+)',body)
        d['draws']=float(g.group(3)); d['dispatches']=float(g.group(4))
        d['frames']=int(m.group(2)); d['t']=t
        rows.append(d); continue
    m=re.search(r'gpu barrier bits: .*UAV to UAV ([\d.]+), of these .* ([\d.]+) \(',line)
    if m and rows: rows[-1]['uav']=float(m.group(1)); rows[-1]['uav_free']=float(m.group(2))
    m=re.search(r'chunks: player x=.* in_vehicle=(\w+) speed_m_s=([\d.]+)',line)
    if m: cur={'car':m.group(1)=='true','spd':float(m.group(2))}
    if rows and 'car' not in rows[-1] and cur: rows[-1].update(cur)
w=[r for r in rows if r.get('title_barrier_calls',0)>300]
print('windows',len(rows),'in world',len(w))
def avg(rs,k): return sum(r.get(k,0)*r['frames'] for r in rs)/max(1,sum(r['frames'] for r in rs))
for name,rs in (('all',w),('foot',[r for r in w if not r.get('car')]),('car',[r for r in w if r.get('car')])):
    if not rs: continue
    fps=sum(r['frames'] for r in rs)/(5*len(rs))
    print(f"{name:5} n={len(rs):3} fps~{fps:5.1f} " + ' '.join(f"{k}={avg(rs,k):.1f}" for k in ['title_barrier_calls','title_globals','title_textures','copy_before','copy_after','clamp_after','barriers_ordering_indirect','barriers_widened','gfx_compute_switches','heap_sets','heap_sets_before_indirect','pipeline_sets','mesh_vertex_switches','indirect_draws','indirect_dispatches','draws','dispatches','uav','uav_free']))
