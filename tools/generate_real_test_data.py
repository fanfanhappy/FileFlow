"""Create a fresh, bounded manual-test dataset; never overwrite an existing folder."""
from pathlib import Path
import argparse,hashlib,json,stat,zipfile,struct,zlib

def png():
    def chunk(kind,data):
        return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data))
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',1,1,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(b'\0\x50\x90\xd0'))+chunk(b'IEND',b'')

def pdf(label):
    text=f'BT /F1 16 Tf 50 740 Td ({label}) Tj ET'.encode('ascii')
    objects=[b'<< /Type /Catalog /Pages 2 0 R >>',b'<< /Type /Pages /Kids [3 0 R] /Count 1 >>',b'<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>',b'<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',b'<< /Length '+str(len(text)).encode()+b' >>\nstream\n'+text+b'\nendstream']
    data=b'%PDF-1.4\n';offsets=[0]
    for i,obj in enumerate(objects,1):offsets.append(len(data));data+=str(i).encode()+b' 0 obj\n'+obj+b'\nendobj\n'
    xref=len(data);data+=b'xref\n0 6\n0000000000 65535 f \n'
    for offset in offsets[1:]:data+=f'{offset:010d} 00000 n \n'.encode()
    return data+b'trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n'+str(xref).encode()+b'\n%%EOF\n'

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--target',required=True);args=parser.parse_args();root=Path(args.target).resolve()
    if root.exists():raise SystemExit('Refusing to overwrite an existing test folder: '+str(root))
    root.mkdir(parents=True);files=[]
    def write(relative,data):
        p=root/relative;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(data if isinstance(data,bytes) else data.encode('utf-8'));files.append(p)
    for i in range(1,13):write(f'01_移动与重命名/资料/报告_{i:02}.pdf',pdf(f'Move test {i}'))
    write('01_移动与重命名/保留说明.txt','这份文本不会被 PDF 规则匹配。\n')
    duplicate=pdf('Duplicate test - keep at least one original')
    for name in ['原件.pdf','副本一.pdf','子目录/副本二.pdf']:write('02_重复检测/'+name,duplicate)
    write('02_重复检测/同大小不同内容_A.txt','AAAA');write('02_重复检测/同大小不同内容_B.txt','BBBB')
    write('02_重复检测/空文件一.txt',b'');write('02_重复检测/空文件二.txt',b'')
    image=png()
    write('02_重复检测/图片原件.png',image);write('02_重复检测/图片副本.png',image)
    for i in range(1,9):write(f'03_复制与冲突/输入/数据_{i:02}.csv',f'id,value\n{i},{i*7}\n')
    write('03_复制与冲突/已有目标/数据_01.csv','existing file - must not overwrite\n')
    write('03_复制与冲突/输入/归档说明.json',json.dumps({'name':'FileFlow test','readonlySource':True},ensure_ascii=False))
    zip_path=root/'03_复制与冲突/输入/有效压缩包.zip'
    with zipfile.ZipFile(zip_path,'w') as z:z.writestr('readme.txt','This is a valid test ZIP.')
    files.append(zip_path)
    for name in ['中文 报告.v2.pdf','报告_😀.pdf','含空格 文件.pdf']:write('04_中文与层级/项目/资料/'+name,pdf('Unicode filename test'))
    write('04_中文与层级/'+'/'.join(f'层级{i:02}' for i in range(1,9))+'/深层文件.txt','Nested content\n')
    for i in range(1,4):write(f'05_目录监听/监听样本_{i}.txt',f'monitor sample {i}\n')
    support=root/'.fileflow-test-support';support.mkdir()
    with (support/'baseline.jsonl').open('w',encoding='utf-8') as out:
        for p in files:
            info=p.stat();out.write(json.dumps(dict(path=str(p.relative_to(root)),size=info.st_size,sha256=hashlib.sha256(p.read_bytes()).hexdigest(),mtimeNs=info.st_mtime_ns,readonly=not bool(info.st_mode&stat.S_IWRITE)),ensure_ascii=False)+'\n')
    print(json.dumps(dict(target=str(root),files=len(files),overwrite=False,baseline=str(support/'baseline.jsonl')),ensure_ascii=False,indent=2))
if __name__=='__main__':main()
