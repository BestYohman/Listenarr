import json
T='2026-11-0%d 10:20:30.1234567'
out=["-- Made-up books in every state the pages know. Written by hand for the recordings; nothing here is real.","PRAGMA foreign_keys=ON;","BEGIN;"]
def q(v):
    if v is None: return 'NULL'
    if isinstance(v,bool): return str(int(v))
    if isinstance(v,(int,float)): return repr(v)
    if isinstance(v,(list,dict)): v=json.dumps(v,ensure_ascii=False)
    return "'"+v.replace("'","''")+"'"
def ins(t,**k): out.append(f'INSERT INTO "{t}" ('+', '.join(f'"{x}"' for x in k)+') VALUES ('+', '.join(q(v) for v in k.values())+');')
def rung(name,p,codec=None,br=None,loss=False,allowed=True):
    d={"Quality":name,"Allowed":allowed,"Priority":p}
    if codec: d.update(Codec=codec,Bitrate=br,IsLossless=loss)
    return d
full=[rung("FLAC",0,"FLAC",None,True),rung("AAC 192kbps",1,"AAC",192),rung("MP3 VBR",2,"MP3",None),rung("MP3 192kbps",3,"MP3",192),rung("AAC 128kbps",4,"AAC",128),rung("MP3 128kbps",5,"MP3",128),rung("AAC 64kbps",6,"AAC",64),rung("MP3 64kbps",7,"MP3",64),rung("OPUS 64kbps",8,"OPUS",64,False,False)]
legacy=[rung("lossless",0),rung("M4B",1),rung("320kbps",2),rung("192kbps",3),rung("64kbps",4)]
def prof(i,n,qs,cut,up=True,fmts=("m4b","mp3","m4a","flac","opus"),default=False):
    ins("QualityProfiles",Id=i,Name=n,Description=None if i>1 else "Takes anything",CutoffQuality=cut,MinimumSize=0,MaximumSize=0,MinimumSeeders=1,IsDefault=default,PreferNewerReleases=True,MaximumAge=0,CreatedAt=T%1,UpdatedAt=T%2,Qualities=qs,PreferredFormats=list(fmts),PreferredWords=["unabridged"],MustNotContain=["abridged sample"],MustContain=[],PreferredLanguages=["English"],MinimumScore=0,CustomGroupNames={"AAC":"Best"} if i==1 else None,UpgradeAllowed=up)
out.append('DELETE FROM "RootFolders"; DELETE FROM "QualityProfiles";')
prof(1,"Any",full,"MP3 128kbps",default=True)
prof(2,"No Upgrades",full,"FLAC",up=False)
prof(3,"Old Labels",legacy,"192kbps")
prof(4,"Only M4B",full,"AAC 128kbps",fmts=("m4b",))
prof(5,"Empty",[],None)
ins("RootFolders",Id=1,Name="Books",Path="/books",IsDefault=True,CreatedAt=T%1)
ins("RootFolders",Id=2,Name="More Books",Path="/more books",IsDefault=False,CreatedAt=T%2,UpdatedAt=T%3)
f=[0];m=[0];x=[0]
def book(i,title,authors,prof=1,files=(),asin=None,region='us',series=None,mon=True,**k):
    d=dict(Id=i,Title=title,Authors=authors,Narrators=k.pop('narr',["Nora Reed"]),PublishYear=k.pop('year','2019'),Genres=k.pop('genres',["Mystery"]),Tags=k.pop('tags',None),Asin=asin,AuthorAsins=k.pop('aas',None),Explicit=False,Abridged=False,Monitored=mon,QualityProfileId=prof,Runtime=k.pop('runtime',600),Language='english',Publisher='Made-up Press',BasePath=f'/books/{(authors or ["Unknown"])[0]}/{title}',Added=T%((i%9)+1))
    if series: d.update(Series=series[0][0],SeriesNumber=series[0][1])
    d.update(k); ins("Audiobooks",**d)
    for n,(s,num) in enumerate(series or []):
        m[0]+=1; ins("AudiobookSeriesMemberships",Id=m[0],AudiobookId=i,SeriesName=s,SeriesNumber=num,SeriesAsin=f'B0SER{m[0]:05d}' if n==0 else None,IsPrimary=n==0,SortOrder=n)
    if asin and len(asin)==10:
        x[0]+=1; ins("AudiobookExternalIdentifiers",Id=x[0],AudiobookId=i,Type="Asin",ValueRaw=asin.lower(),ValueNormalized=asin,Region=region,IsPrimary=True,Source="Provider",CreatedAt=T%3,UpdatedAt=T%4)
    for (ext,codec,cont,br,secs,size) in files:
        f[0]+=1; ins("AudiobookFiles",Id=f[0],AudiobookId=i,Path=f'/books/{(authors or ["Unknown"])[0]}/{title}/{title} {f[0]}{ext}',Size=size,DurationSeconds=secs,Format=(ext[1:] or None),Container=cont,Codec=codec,Bitrate=br,SampleRate=44100 if codec else None,Channels=2 if codec else None,CreatedAt=T%5,Source="import")
mp3=lambda b:('.mp3','mp3','MP3',b,18000.5,144000000); m4b=lambda b:('.m4b','aac','M4B',b,36000.25,288000000)
book(1,"A Quiet Harbor",["Ada Lowell"],files=[mp3(128000),mp3(64000)],asin="B0TEST0001",series=[("Harbor Lane","1"),("Harbor World","3")],Description="<p>The first <b>harbor</b> book.</p>",Subtitle="Harbor Lane, Book 1",PublishedDate="2019-05-04",Isbn=["9780306406157","0-306-40615-2"],ImageUrl="/api/v1/images/B0TEST0001",aas=["B0AUTH0001"])
book(2,"a second harbor",["Ada Lowell","Ben Cho"],files=[mp3(64000)],asin="B0TEST0002",series=[("Harbor Lane","2")],FilePath="/books/old/second.mp3",FileSize=123456)
book(3,"The Last Harbor",["Ada Lowell"],asin="B0TEST0003",series=[("Harbor Lane","10")])
book(4,"Zephyr & Sons",["Ben Cho"],prof=2,files=[mp3(64000)],asin="B0TEST0004")
book(5,"Éclair Days",["Chloé Dupont"],prof=3,files=[m4b(127241)],asin="B0TEST0005",region='fr')
book(6,"Ebb Tide",["Chloé Dupont"],prof=3,files=[mp3(192000)],asin="B0TEST0006",series=[("Tides","0.5")])
book(7,"Unmonitored One",["Dev Anand"],mon=False,asin="B0TEST0007")
book(8,"Waiting To Arrive",["Dev Anand"],asin="B0TEST0008")
book(9,"Only Path Known",["Eva Stone"],files=[('.flac',None,None,None,None,None)],asin="B0TEST0009")
book(10,"Wrong Format",["Eva Stone"],prof=4,files=[mp3(192000)],asin="B0TEST0010")
book(11,"Pinned Quality",["Eva Stone"],files=[mp3(64000)],asin="B0TEST0011",Quality="AAC 192kbps")
book(12,"No Profile",["Finn Gray"],prof=None,files=[mp3(32000)],asin="B0TEST0012",region=None)
book(13,"No Number",["Finn Gray"],asin=None,OpenLibraryId="OL123M")
book(14,"Bad Number",["Finn Gray"],asin="BAD-1")
book(15,None,None,asin="B0TEST0015",narr=None,genres=None,year=None,runtime=None)
book(16,"Opus Only",["Gia Hall"],files=[('.opus','opus','OGG',64000,7200.0,57000000)],asin="B0TEST0016",tags=["owned","loved"])
book(17,"Lossless Joy",["Gia Hall"],files=[('.flac','flac','FLAC',700000,7200.0,630000000)],asin="B0TEST0017",prof=3)
book(18,"Old Path Only",["Gia Hall"],FilePath="/books/old/path.m4b",FileSize=99,asin="B0TEST0018")
book(19,"Empty Profile",["Gia Hall"],prof=5,files=[m4b(64000)],asin="B0TEST0019")
book(20,"Nearly Enough",["Hal Ito"],files=[mp3(122000)],asin="B0TEST0020",series=[("Tides","1")])
def dl(i,b,title,status,**k):
    ins("Downloads",Id=i,AudiobookId=b,Title=title,Artist="",Album="",OriginalUrl="https://example.invalid/"+i,Status=status,Progress=k.pop('p','0.0'),TotalSize=k.pop('size',1000),DownloadedSize=0,DownloadPath="",FinalPath="",StartedAt=T%6,DownloadClientId="client-1",Metadata=k.pop('meta',{}),**k)
dl("11111111-aaaa-4aaa-8aaa-000000000001",8,"Waiting To Arrive [M4B] [64 Kbps]",1,p='42.5',meta={"Source":"Example Indexer","Quality":"AAC 64kbps"})
dl("11111111-aaaa-4aaa-8aaa-000000000002",3,"The Last Harbor (Broken)",4,ErrorMessage="Aborted, cannot be completed",meta={"Source":"Other Indexer"})
dl("11111111-aaaa-4aaa-8aaa-000000000003",1,"A Quiet Harbor [MP3] [128 Kbps]",7,p='100.0',size=288000000,meta={"Source":"Example Indexer"},CompletedAt=T%7)
def hi(i,b,t,e,day,msg=None,src=None,outcome=1,**k):
    ins("History",Id=i,AudiobookId=b,AudiobookTitle=t,EventType=e,Message=msg,Source=src,Timestamp=T%day,Data=k.pop('data',None),NotificationSent=False,CorrelationId=f'c{i:031d}',Outcome=outcome,**k)
D="11111111-AAAA-4AAA-8AAA-00000000000"
hi(1,1,"A Quiet Harbor","Added",1,"Added to library","Library")
hi(2,1,"A Quiet Harbor","Grabbed",2,"Grabbed","Example Indexer",0,DownloadId=D+"3",SourceTitle="A Quiet Harbor [MP3] [128 Kbps]",DownloadClientId="client-1")
hi(3,1,"A Quiet Harbor","Imported",3,"Download import committed","DownloadImport",1,DownloadId=D+"3",SourceTitle="A Quiet Harbor [MP3] [128 Kbps]")
hi(4,3,"The Last Harbor","DownloadFailed",4,"SABnzbd: Aborted","DownloadMonitor",2,DownloadId=D+"2",SourceTitle="The Last Harbor (Broken)",Error="Aborted, cannot be completed")
hi(5,8,"Waiting To Arrive","Grabbed",5,"Grabbed","Example Indexer",0,DownloadId=D+"1",SourceTitle="Waiting To Arrive [M4B] [64 Kbps]")
hi(6,None,"Gone Book","Deleted",5,"Deleted from library","Library")
hi(7,4,"Zephyr & Sons","QualitySkipped",6,"Not an upgrade","DownloadImport",3)
for i,(b,t,s,d,r) in enumerate([(3,"The Last Harbor (Broken)",5000,4,"Aborted, cannot be completed"),(1,"A Quiet Harbor 32k",None,5,"Batch skipped because the entire release is not a strict quality upgrade"),(3,"The Last Harbor [MP3]",7000000,6,"Nobody shared any of this torrent in 6 hours")],1):
    ins("BlockedReleases",Id=i,AudiobookId=b,ReleaseIdentifier=f'made-up-{i}',Title=t,Size=s,BlockedAt=T%d,Reason=r)
import hashlib,base64
salt=b'0123456789abcdef'; h=hashlib.pbkdf2_hmac('sha256',b'correct horse',salt,100000,32)
ins("Users",Id=1,Username="Admin",PasswordHash=base64.b64encode(salt).decode()+':'+base64.b64encode(h).decode(),Email=None,IsAdmin=True,CreatedAt=T%1)
out.append("COMMIT;"); open('rust/reference/seed.sql','w').write('\n'.join(out)+'\n')
