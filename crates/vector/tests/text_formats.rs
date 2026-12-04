use crunch_testing::snapshot;

snapshot!(
    eps_paths_and_text,
    crunch_vector::convert,
    Eps -> Svg,
    "
    %!PS-Adobe-3.0 EPSF-3.0
    %%BoundingBox: 0 0 200 100
    /square { newpath 0 0 moveto 40 0 rlineto 0 40 rlineto -40 0 rlineto closepath } def
    gsave 10 10 translate 1 0 0 setrgbcolor square fill grestore
    gsave 60 10 translate 0 0 1 setrgbcolor 2 setlinewidth square stroke grestore
    newpath 150 50 30 0 360 arc closepath 0.5 setgray fill
    /Helvetica findfont 12 scalefont setfont
    10 80 moveto (Hello) show
    showpage
    "
);

snapshot!(
    eps_control_flow,
    crunch_vector::convert,
    Eps -> Svg,
    "
    %!PS-Adobe-3.0 EPSF-3.0
    %%BoundingBox: 0 0 100 100
    0 1 3 { /i exch def newpath i 20 mul 10 moveto 10 0 rlineto 0 10 rlineto closepath fill } for
    2 { 0 0 1 0 setcmykcolor } repeat
    /count 0 def
    { count 2 ge { exit } if /count count 1 add def 10 count 30 mul moveto 50 0 rlineto stroke } loop
    1 2 lt { 0 50 moveto 10 10 50 10 20 90 curveto stroke } { } ifelse
    "
);

snapshot!(
    ps_runs_until_the_first_page,
    crunch_vector::convert,
    Ps -> Svg,
    "
    %!PS-Adobe-3.0
    %%BoundingBox: 0 0 100 100
    newpath 10 10 moveto 90 90 lineto stroke
    showpage
    newpath 10 90 moveto 90 10 lineto stroke
    showpage
    "
);

snapshot!(
    ps_rejects_endless_loops,
    crunch_vector::convert,
    Ps -> Svg,
    "
    %!PS
    { } loop
    "
);

snapshot!(
    ps_reports_unknown_operators,
    crunch_vector::convert,
    Ps -> Svg,
    "
    %!PS
    frobnicate
    "
);

snapshot!(
    ps_handles_dictionaries_and_stopped,
    crunch_vector::convert,
    Ps -> Svg,
    "
    %!PS
    %%BoundingBox: 0 0 50 50
    /box 3 dict def
    box begin /size 20 def end
    { undefinedname } stopped { box /size get } { 0 } ifelse
    /side exch def
    newpath 5 5 moveto side 0 rlineto 0 side rlineto closepath eofill
    "
);

snapshot!(
    sk_shapes,
    crunch_vector::convert,
    Sk -> Svg,
    "
    ##Sketch 1 2
    document()
    layout('A4',0)
    layer('Layer 1',1,1,0,0,(0,0,0))
    fp((1,0,0))
    lw(2)
    r(100,0,0,50,10,20)
    fe()
    lp((0,0,1))
    e(30,0,0,30,200,200)
    b()
    bs(10,10,0)
    bs(100,10,0)
    bc(120,20,120,60,100,80,0)
    bC()
    Fn('Helvetica-Bold')
    Fs(18)
    txt('Sketch',(1,0,0,1,50,400))
    guidelayer('Guide Lines',1,0,0,1,(0,0,1))
    r(10,0,0,10,0,0)
    "
);

snapshot!(
    sk1_shapes_and_colors,
    crunch_vector::convert,
    Sk1 -> Svg,
    "
    ##sK1 1 2
    document()
    layout('A4',(595.276,841.89),0)
    page('','A4',(595.276,841.89),0)
    layer('Layer 1',1,1,0,0,('RGB',0.196,0.314,0.635))
    fp(('CMYK',0.0,1.0,1.0,0.0))
    lp(('RGB',0.0,0.5,0.0))
    lw(1.5)
    r(80,0,0,40,20,700,0.1,0.1)
    fp(('RGB',0.0,0.0,1.0))
    e(25,0,0,25,300,500,0.0,3.14159,2)
    txt('\\u0048\\u0069',(1,0,0,1,100,100),0,0,1.0,1.0,1.0)
    "
);
